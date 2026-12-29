//! The only part of Kanso that talks to Servo.

mod delegate;
pub mod input;
mod shield;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use euclid::Scale;
use euclid::default::Rect;
use servo::{
    CreateNewWebViewRequest, Cursor, EventLoopWaker, InputEvent, LoadStatus,
    OffscreenRenderingContext, Opts, Preferences, RenderingContext, Servo, ServoBuilder, Theme,
    UserContentManager, WebView, WebViewBuilder, WebViewId, WindowRenderingContext,
};
use url::Url;
use winit::dpi::PhysicalSize;
use winit::event_loop::EventLoopProxy;
use winit::window::Window;

use crate::app::UserEvent;
use crate::net::{self, blocker::Blocker};
use crate::state::{Blocking, Tab, TabId};
use delegate::{Delegate, Signal};

/// Copies a page that was painted off screen into the window.
pub type Blit = Box<dyn Fn(&egui_glow::glow::Context, Rect<i32>) + Send + Sync>;

pub enum Event {
    Title(TabId, String),
    Address(TabId, Url),
    Closed(TabId),
    Popup(TabId, CreateNewWebViewRequest),
}

struct Page {
    webview: WebView,
    context: Rc<OffscreenRenderingContext>,
    on_screen: bool,
    /// It has shown something. Until then Servo draws it plain white.
    has_content: bool,
    crashed: bool,
}

/// Field order matters: pages go first, then Servo, then the GL context.
pub struct Engine {
    pages: HashMap<TabId, Page>,
    delegate: Rc<Delegate>,
    servo: Servo,
    window_context: Rc<WindowRenderingContext>,
    scale: f32,
    theme: Theme,
}

impl Engine {
    pub fn new(
        window: Rc<Window>,
        window_context: Rc<WindowRenderingContext>,
        waker: Waker,
        profile: PathBuf,
        theme: Theme,
    ) -> Self {
        let servo = ServoBuilder::default()
            .opts(Opts {
                config_dir: Some(profile),
                ..Opts::default()
            })
            .preferences(Preferences {
                // Upgrades every http and ws request, not only navigations.
                network_enforce_tls_enabled: true,
                network_local_directory_listing_enabled: false,
                devtools_server_enabled: false,
                ..Preferences::default()
            })
            .event_loop_waker(Box::new(waker))
            .build();
        let delegate = Rc::new(Delegate::new(window.clone()));
        servo.set_delegate(delegate.clone());
        Self {
            pages: HashMap::new(),
            delegate,
            servo,
            window_context,
            scale: window.scale_factor() as f32,
            theme,
        }
    }

    /// Lets Servo work, then reports what changed.
    pub fn spin(&mut self) -> Vec<Event> {
        self.servo.spin_event_loop();
        self.delegate
            .take_signals()
            .into_iter()
            .filter_map(|(id, signal)| {
                let (&tab, page) = self.pages.iter_mut().find(|(_, p)| p.webview.id() == id)?;
                match signal {
                    Signal::Title(title) => Some(Event::Title(tab, title)),
                    Signal::Address(url) => Some(Event::Address(tab, url)),
                    Signal::Closed => Some(Event::Closed(tab)),
                    Signal::Popup(request) => Some(Event::Popup(tab, request)),
                    Signal::Crashed(reason) => {
                        log::error!("a page crashed: {reason}");
                        page.crashed = true;
                        None
                    }
                }
            })
            .collect()
    }

    /// Paints a tab at the given size if it changed, creating its page the
    /// first time. `None` when it crashed or has nothing to show yet.
    pub fn paint(&mut self, tab: &Tab, size: PhysicalSize<u32>) -> Option<Blit> {
        let size = PhysicalSize::new(size.width.max(1), size.height.max(1));
        if !self.pages.contains_key(&tab.id) {
            let context = Rc::new(self.window_context.offscreen_context(size));
            let builder = WebViewBuilder::new(&self.servo, context.clone())
                .url(net::upgrade(tab.url.clone()));
            self.add_page(tab.id, builder, context);
        }
        let page = self.pages.get_mut(&tab.id)?;
        if page.crashed {
            return None;
        }
        let resized = page.context.size() != size;
        if resized {
            page.webview.resize(size);
        }
        // Drawing the UI again must not make Servo draw the page again.
        if self.delegate.take_new_frame(page.webview.id()) || resized {
            page.webview.paint();
        }
        page.has_content |= page.webview.load_status() != LoadStatus::Started;
        if page.has_content {
            page.context.render_to_parent_callback()
        } else {
            None
        }
    }

    /// Accepts a `window.open` request as the page of a new tab.
    pub fn adopt_popup(&mut self, tab: TabId, opener: TabId, request: CreateNewWebViewRequest) {
        let size = self
            .pages
            .get(&opener)
            .map_or(PhysicalSize::new(1024, 768), |p| p.context.size());
        let context = Rc::new(self.window_context.offscreen_context(size));
        let builder = request.builder(context.clone());
        self.add_page(tab, builder, context);
    }

    fn add_page(
        &mut self,
        tab: TabId,
        builder: WebViewBuilder,
        context: Rc<OffscreenRenderingContext>,
    ) {
        let contents = Rc::new(UserContentManager::new(&self.servo));
        let webview = builder
            .hidpi_scale_factor(Scale::new(self.scale))
            .user_content_manager(contents)
            .delegate(self.delegate.clone())
            .build();
        self.delegate.shield.add(webview.id());
        webview.notify_theme_change(self.theme);
        webview.show();
        let page = Page {
            webview,
            context,
            on_screen: true,
            has_content: false,
            crashed: false,
        };
        self.pages.insert(tab, page);
    }

    /// Pages that are not on screen stop drawing and animating.
    pub fn set_on_screen(&mut self, is_visible: impl Fn(TabId) -> bool) {
        for (&tab, page) in &mut self.pages {
            let visible = is_visible(tab);
            if visible != page.on_screen {
                page.on_screen = visible;
                if visible {
                    page.webview.show();
                } else {
                    page.webview.hide();
                }
            }
        }
    }

    /// Gives the keyboard to one page, or to none.
    pub fn focus(&self, tab: Option<TabId>) {
        for (&id, page) in &self.pages {
            let focus = Some(id) == tab;
            if page.webview.focused() != focus {
                page.webview.set_focused(focus);
            }
        }
    }

    pub fn navigate(&mut self, tab: TabId, url: Url) {
        // A crashed page cannot load again: a new one is made on next paint.
        if self.pages.get(&tab).is_some_and(|p| p.crashed) {
            self.close(tab);
        } else if let Some(page) = self.pages.get(&tab) {
            page.webview.load(net::upgrade(url));
        }
    }

    pub fn reload(&mut self, tab: TabId) {
        if self.is_crashed(tab) {
            self.close(tab);
        } else if let Some(page) = self.pages.get(&tab) {
            page.webview.reload();
        }
    }

    pub fn go_back(&self, tab: TabId) {
        if let Some(page) = self.pages.get(&tab)
            && page.webview.can_go_back()
        {
            page.webview.go_back(1);
        }
    }

    pub fn go_forward(&self, tab: TabId) {
        if let Some(page) = self.pages.get(&tab)
            && page.webview.can_go_forward()
        {
            page.webview.go_forward(1);
        }
    }

    pub fn can_go_back(&self, tab: TabId) -> bool {
        self.pages
            .get(&tab)
            .is_some_and(|p| p.webview.can_go_back())
    }

    pub fn can_go_forward(&self, tab: TabId) -> bool {
        self.pages
            .get(&tab)
            .is_some_and(|p| p.webview.can_go_forward())
    }

    pub fn is_loading(&self, tab: TabId) -> bool {
        self.pages
            .get(&tab)
            .is_some_and(|p| !p.crashed && p.webview.load_status() != LoadStatus::Complete)
    }

    pub fn is_crashed(&self, tab: TabId) -> bool {
        self.pages.get(&tab).is_some_and(|p| p.crashed)
    }

    pub fn cursor(&self, tab: TabId) -> Cursor {
        self.pages
            .get(&tab)
            .map_or(Cursor::Default, |p| p.webview.cursor())
    }

    /// Multiplies the zoom of a page, or resets it with `None`.
    pub fn zoom(&self, tab: TabId, factor: Option<f32>) {
        if let Some(page) = self.pages.get(&tab) {
            let zoom = factor.map_or(1.0, |f| (page.webview.page_zoom() * f).clamp(0.3, 5.0));
            page.webview.set_page_zoom(zoom);
        }
    }

    pub fn send(&self, tab: TabId, event: InputEvent) {
        if let Some(page) = self.pages.get(&tab).filter(|p| !p.crashed) {
            page.webview.notify_input_event(event);
        }
    }

    pub fn close(&mut self, tab: TabId) {
        if let Some(page) = self.pages.remove(&tab) {
            self.delegate.forget(page.webview.id());
        }
    }

    /// Pages that are already there keep what they have hidden until they
    /// load again. Their next requests follow the new lists.
    pub fn set_blocker(&self, blocker: Option<Rc<Blocker>>) {
        self.delegate.shield.set_blocker(blocker);
    }

    pub fn set_blocking(&self, blocking: Blocking) {
        self.delegate.shield.set_blocking(blocking);
    }

    /// How many requests of the page in a tab were refused.
    pub fn blocked(&self, tab: TabId) -> u32 {
        self.pages
            .get(&tab)
            .map_or(0, |p| self.delegate.shield.blocked(p.webview.id()))
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        for page in self.pages.values() {
            page.webview.notify_theme_change(theme);
        }
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale;
        for page in self.pages.values() {
            page.webview.set_hidpi_scale_factor(Scale::new(scale));
        }
    }
}

/// Wakes the window's event loop from Servo's threads. Many wakes before the
/// loop runs count as one.
#[derive(Clone)]
pub struct Waker {
    proxy: EventLoopProxy<UserEvent>,
    pending: Arc<AtomicBool>,
}

impl Waker {
    pub fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        Self {
            proxy,
            pending: Arc::default(),
        }
    }

    /// Call before spinning Servo, so that no wake is lost.
    ///
    /// This has to be a swap. A plain store may take effect only after the
    /// spin has looked at the queues; a wake in between would see the old
    /// `true`, send nothing, and leave its message waiting for ever.
    pub fn reset(&self) {
        self.pending.swap(false, Ordering::AcqRel);
    }
}

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }

    fn wake(&self) {
        if !self.pending.swap(true, Ordering::AcqRel) {
            // The loop is gone only while the app is closing.
            let _ = self.proxy.send_event(UserEvent::ServoWake);
        }
    }
}

type PageId = WebViewId;
