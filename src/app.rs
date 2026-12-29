//! The window, the event loop, and the one place where the state changes.

use std::rc::Rc;
use std::time::{Duration, Instant};

use egui_glow::EguiGlow;
use servo::{RenderingContext, WindowRenderingContext};
use url::Url;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{DeviceId, ElementState, KeyEvent, MouseButton, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{Window, WindowId};

use crate::engine::{Engine, Event, Waker, input};
use crate::net::blocker::{Lists, Update};
use crate::shortcuts;
use crate::state::{self, BrowserState, Paths, TabId, WindowGeometry};
use crate::theme;
use crate::ui::{Chrome, Command, Filters, OpenIn};

/// Changes are written to disk together, this long after the first one.
const SAVE_DELAY: Duration = Duration::from_millis(1500);
/// The interface animates at 120 frames per second at most.
const MIN_FRAME: Duration = Duration::from_millis(8);

#[derive(Debug)]
pub enum UserEvent {
    ServoWake,
    /// egui wants to draw again at this time.
    RepaintAt(Instant),
    /// The update of the filter lists has ended.
    Filters(Box<Update>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Quit,
    SwitchWorkspace,
}

pub struct App {
    paths: Paths,
    state: BrowserState,
    proxy: EventLoopProxy<UserEvent>,
    browser: Option<Browser>,
    repaint_at: Option<Instant>,
    save_at: Option<Instant>,
    exit: Exit,
}

/// Field order matters: Servo and egui let go of the GL context before the
/// window closes.
struct Browser {
    engine: Engine,
    egui: EguiGlow,
    context: Rc<WindowRenderingContext>,
    window: Rc<Window>,
    waker: Waker,
    chrome: Chrome,
    lists: Lists,
    pointer: Pointer,
    modifiers: ModifiersState,
    window_focused: bool,
}

#[derive(Default)]
struct Pointer {
    /// In egui points, `None` outside the window.
    at: Option<egui::Pos2>,
    /// The page that got a button press keeps the pointer until its release.
    pressed_in: Option<TabId>,
    buttons_down: usize,
    /// The page that last heard about the pointer.
    over: Option<TabId>,
    /// It left the window with a button down: told to everyone at the release.
    left: Option<DeviceId>,
}

impl App {
    pub fn new(paths: Paths, state: BrowserState, proxy: EventLoopProxy<UserEvent>) -> Self {
        Self {
            paths,
            state,
            proxy,
            browser: None,
            repaint_at: None,
            save_at: None,
            exit: Exit::Quit,
        }
    }

    pub fn exit(&self) -> Exit {
        self.exit
    }

    fn start(&self, event_loop: &ActiveEventLoop) -> Result<Browser, Box<dyn std::error::Error>> {
        let window = Rc::new(event_loop.create_window(window_attributes(event_loop, &self.state))?);
        let context = Rc::new(
            WindowRenderingContext::new(
                event_loop.display_handle()?,
                window.window_handle()?,
                at_least_one(window.inner_size()),
            )
            .map_err(|e| format!("no usable graphics driver: {e:?}"))?,
        );
        context
            .make_current()
            .map_err(|e| format!("the graphics context failed: {e:?}"))?;

        let system = theme::from_system(window.theme());
        let egui = EguiGlow::new(
            event_loop,
            context.glow_gl_api(),
            None,
            Some(window.scale_factor() as f32),
            false,
        );
        theme::install(&egui.egui_ctx, self.state.active().accent);
        egui.egui_ctx.set_theme(system);
        let proxy = self.proxy.clone();
        egui.egui_ctx.set_request_repaint_callback(move |info| {
            // A failure means the loop is closing.
            if let Some(at) = Instant::now().checked_add(info.delay.max(MIN_FRAME)) {
                let _ = proxy.send_event(UserEvent::RepaintAt(at));
            }
        });

        // Servo saves the cookies here on exit, and panics if it cannot.
        let profile = self.paths.profile(self.state.active_id());
        std::fs::create_dir_all(&profile)?;
        let waker = Waker::new(self.proxy.clone());
        let engine = Engine::new(
            window.clone(),
            context.clone(),
            waker.clone(),
            profile,
            theme::for_pages(system),
        );
        // Before the first page, or that one would load its ads.
        let lists = Lists::at(self.paths.filters());
        let blocker = lists.load().map(Rc::new);
        let mut chrome = Chrome::default();
        chrome.filters.ready = blocker.is_some();
        chrome.filters.updated = lists.updated();
        engine.set_blocker(blocker);
        engine.set_blocking(self.state.prefs.blocking.clone());
        window.set_visible(true);
        window.request_redraw();
        Ok(Browser {
            engine,
            egui,
            context,
            window,
            waker,
            chrome,
            lists,
            pointer: Pointer::default(),
            modifiers: ModifiersState::empty(),
            window_focused: true,
        })
    }

    fn changed(&mut self) {
        self.save_at
            .get_or_insert_with(|| Instant::now() + SAVE_DELAY);
    }

    fn save(&mut self) {
        self.save_at = None;
        if let Err(e) = state::save(&self.paths, &self.state) {
            log::error!("the state could not be saved: {e}");
        }
    }

    /// Lets Servo work and brings its news into the state.
    fn spin(&mut self) {
        let Some(browser) = &mut self.browser else {
            return;
        };
        browser.waker.reset();
        let events = browser.engine.spin();
        if events.is_empty() {
            return;
        }
        for event in events {
            match event {
                Event::Title(id, title) => {
                    if let Some(tab) = self.state.active_mut().tab_mut(id) {
                        tab.title = title;
                    }
                }
                Event::Address(id, url) => {
                    if let Some(tab) = self.state.active_mut().tab_mut(id) {
                        tab.url = url;
                    }
                }
                Event::Closed(id) => {
                    browser.engine.close(id);
                    self.state.active_mut().close(id);
                }
                Event::Popup(opener, request) => {
                    let blank = Url::parse("about:blank").expect("a valid address");
                    let id = self.state.open_tab(blank, true);
                    browser.engine.adopt_popup(id, opener, request);
                }
            }
        }
        browser.window.request_redraw();
        self.changed();
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        let Some(browser) = &mut self.browser else {
            return;
        };
        self.repaint_at = None;
        let size = browser.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return; // Minimised.
        }
        let commands = browser.draw(&self.state, size);
        for command in commands {
            self.run(command, event_loop);
        }
    }

    fn run(&mut self, command: Command, event_loop: &ActiveEventLoop) {
        let Some(browser) = &mut self.browser else {
            return;
        };
        let engine = &mut browser.engine;
        let focused = self.state.active().focused();
        match command {
            Command::OpenBar(target) => {
                let current = focused.and_then(|id| self.state.active().tab(id));
                let (target, text) = match (target, current) {
                    (OpenIn::CurrentTab, Some(tab)) => (target, tab.url.to_string()),
                    _ => (OpenIn::NewTab, String::new()),
                };
                browser.chrome.bar.open(target, text);
            }
            Command::Go(destination, target) => {
                let url = destination.into_url();
                match focused {
                    Some(id) if target == OpenIn::CurrentTab => {
                        if let Some(tab) = self.state.active_mut().tab_mut(id) {
                            tab.url = url.clone();
                            tab.title.clear();
                        }
                        engine.navigate(id, url);
                    }
                    // Its page is created when it is first drawn.
                    _ => {
                        self.state.open_tab(url, true);
                    }
                }
            }
            Command::Back => focused.into_iter().for_each(|id| engine.go_back(id)),
            Command::Forward => focused.into_iter().for_each(|id| engine.go_forward(id)),
            Command::Reload => focused.into_iter().for_each(|id| engine.reload(id)),
            Command::Zoom(factor) => focused.into_iter().for_each(|id| engine.zoom(id, factor)),

            Command::SelectTab(id) => self.state.active_mut().select(id),
            Command::CycleTab(step) => self.state.active_mut().cycle(step),
            Command::CloseTab(id) => {
                engine.close(id);
                self.state.active_mut().close(id);
            }
            Command::CloseFocusedTab => {
                if let Some(id) = focused {
                    engine.close(id);
                    self.state.active_mut().close(id);
                }
            }

            Command::OpenSplit(id) => self.state.active_mut().open_split(id),
            Command::CloseSplit => self.state.active_mut().close_split(),
            Command::ToggleSplit => {
                let workspace = self.state.active_mut();
                match focused {
                    Some(_) if workspace.split().is_some() => workspace.close_split(),
                    Some(id) => workspace.open_split(id),
                    None => {}
                }
            }
            Command::SetSplitRatio(ratio) => self.state.active_mut().set_split_ratio(ratio),

            Command::SwitchWorkspace(id) => {
                if self.state.activate(id) {
                    self.exit = Exit::SwitchWorkspace;
                    event_loop.exit();
                }
            }
            Command::AddWorkspace(name) => {
                self.state.add_workspace(&name);
            }
            Command::RenameWorkspace(id, name) => self.state.rename_workspace(id, &name),
            Command::DeleteWorkspace(id) => {
                if self.state.remove_workspace(id)
                    && let Err(e) = self.paths.delete_profile(id)
                {
                    log::error!("the workspace's data could not be deleted: {e}");
                }
            }

            Command::ToggleCompact => self.state.prefs.compact ^= true,
            Command::ToggleSidebar => self.state.prefs.sidebar_open ^= true,
            Command::SetSidebarOpen(open) => self.state.prefs.sidebar_open = open,
            Command::SetSidebarWidth(width) => self.state.prefs.sidebar_width = width,

            Command::UpdateFilters => browser.update_filters(self.proxy.clone()),
            Command::SetBlocking(on) => {
                self.state.prefs.blocking.on = on;
                engine.set_blocking(self.state.prefs.blocking.clone());
                focused.into_iter().for_each(|id| engine.reload(id));
            }
            Command::SetBlockingOn { site, on } => {
                self.state.prefs.blocking.set_site(&site, on);
                engine.set_blocking(self.state.prefs.blocking.clone());
                focused.into_iter().for_each(|id| engine.reload(id));
            }
        }
        browser.window.request_redraw();
        self.changed();
    }

    fn key(&mut self, event: &KeyEvent, event_loop: &ActiveEventLoop) {
        let Some(browser) = &self.browser else {
            return;
        };
        if event.state == ElementState::Pressed
            && let Some(command) = shortcuts::find(&event.logical_key, browser.modifiers)
        {
            self.run(command, event_loop);
        } else if !browser.has_keyboard()
            && let Some(tab) = self.state.active().focused()
        {
            // Servo must get either the clipboard action or the key, not both.
            let event = input::clipboard(event, browser.modifiers)
                .unwrap_or_else(|| input::keyboard(event, browser.modifiers));
            browser.engine.send(tab, event);
        }
    }

    fn press(&mut self, state: ElementState, button: MouseButton) {
        let Some(browser) = &mut self.browser else {
            return;
        };
        let Some(at) = browser.pointer.at else {
            return;
        };
        let pointer = &mut browser.pointer;
        let target = match state {
            ElementState::Pressed => {
                if pointer.buttons_down == 0 {
                    let page = browser.chrome.page_at(&browser.egui.egui_ctx, at);
                    pointer.pressed_in = page.map(|p| p.tab);
                    if let Some(page) = page {
                        self.state.active_mut().focus_pane(page.pane);
                        browser.window.request_redraw();
                    }
                }
                pointer.buttons_down += 1;
                pointer.pressed_in
            }
            ElementState::Released => {
                pointer.buttons_down = pointer.buttons_down.saturating_sub(1);
                if pointer.buttons_down == 0 {
                    pointer.pressed_in.take()
                } else {
                    pointer.pressed_in
                }
            }
        };
        if let Some(tab) = target
            && let Some(at) = browser.in_page(tab, at)
        {
            browser.engine.send(tab, input::button(state, button, at));
        }
    }

    fn remember_geometry(&mut self) {
        let Some(browser) = &self.browser else {
            return;
        };
        let window = &browser.window;
        let maximized = window.is_maximized();
        let size = window.inner_size();
        if window.is_minimized() == Some(true) || size.width == 0 {
            return;
        }
        let geometry = match (&self.state.window, window.outer_position()) {
            // Keep the size to go back to.
            (Some(old), _) if maximized => WindowGeometry { maximized, ..*old },
            (_, Ok(at)) => WindowGeometry {
                x: at.x,
                y: at.y,
                width: size.width,
                height: size.height,
                maximized,
            },
            _ => return, // Wayland does not tell.
        };
        if self.state.window != Some(geometry) {
            self.state.window = Some(geometry);
            self.changed();
        }
    }
}

impl Browser {
    fn draw(&mut self, state: &BrowserState, size: PhysicalSize<u32>) -> Vec<Command> {
        let mut commands = Vec::new();
        if let Err(e) = self.context.make_current() {
            log::error!("the graphics context was lost: {e:?}");
            return commands;
        }
        let (chrome, engine) = (&mut self.chrome, &mut self.engine);
        self.egui.run(&self.window, |ui| {
            // egui may run this twice for one frame.
            commands.clear();
            chrome.show(ui, state, engine, &mut commands);
        });

        let page = state
            .active()
            .focused()
            .filter(|_| self.window_focused && !self.has_keyboard());
        self.engine.focus(page);

        // Painting pages left their own framebuffers bound.
        self.context.prepare_for_rendering();
        let background = self.egui.egui_ctx.global_style().visuals.panel_fill;
        self.egui
            .painter
            .clear(size.into(), egui::Rgba::from(background).to_array());
        self.egui.paint(&self.window);
        self.context.present();
        commands
    }

    /// The only connection Kanso makes for itself, and only when asked to.
    fn update_filters(&mut self, proxy: EventLoopProxy<UserEvent>) {
        if std::mem::replace(&mut self.chrome.filters.updating, true) {
            return;
        }
        let lists = self.lists.clone();
        std::thread::spawn(move || {
            // A failure means Kanso is closing. The lists are on disk.
            let _ = proxy.send_event(UserEvent::Filters(Box::new(lists.update())));
        });
    }

    fn filters_updated(&mut self, update: Update) {
        self.chrome.filters = Filters {
            ready: update.blocker.is_some(),
            updated: self.lists.updated(),
            updating: false,
            failed: update.failed,
        };
        self.engine.set_blocker(update.blocker.map(Rc::new));
        self.window.request_redraw();
    }

    /// Kanso and the pages in it change together.
    fn set_theme(&mut self, theme: egui::Theme) {
        self.egui.egui_ctx.set_theme(theme);
        self.engine.set_theme(theme::for_pages(theme));
    }

    /// Whether typing goes to Kanso's own fields.
    fn has_keyboard(&self) -> bool {
        self.chrome.bar.is_open() || self.egui.egui_ctx.egui_wants_keyboard_input()
    }

    /// From window points to the pixels of a page.
    fn in_page(&self, tab: TabId, at: egui::Pos2) -> Option<egui::Pos2> {
        let origin = self.chrome.page(tab)?.rect.min;
        let scale = self.egui.egui_ctx.pixels_per_point();
        Some(((at - origin) * scale).to_pos2())
    }

    /// Returns whether the interface has to be drawn again.
    fn pointer_moved(&mut self, to: Option<egui::Pos2>, state: &BrowserState) -> bool {
        let was_over_page = self.pointer.over.is_some();
        self.pointer.at = to;
        let target = match (self.pointer.pressed_in, to) {
            (Some(tab), _) => Some(tab),
            // A drag that began in the interface stays there.
            (None, Some(at)) if self.pointer.buttons_down == 0 => {
                self.chrome.page_at(&self.egui.egui_ctx, at).map(|p| p.tab)
            }
            _ => None,
        };
        if let Some(old) = self.pointer.over
            && Some(old) != target
        {
            self.engine.send(old, input::pointer_left());
        }
        self.pointer.over = target;
        if let (Some(tab), Some(at)) = (target, to)
            && let Some(at) = self.in_page(tab, at)
        {
            self.engine.send(tab, input::pointer_moved(at));
        }
        let stays_on_page = was_over_page && target.is_some();
        !stays_on_page || to.is_some_and(|at| self.chrome.follows_pointer(state, at))
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.browser.is_some() {
            return;
        }
        match self.start(event_loop) {
            Ok(browser) => self.browser = Some(browser),
            Err(e) => {
                log::error!("Kanso could not start: {e}");
                eprintln!("Kanso could not start: {e}");
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::ServoWake => self.spin(),
            UserEvent::RepaintAt(at) => {
                self.repaint_at = Some(self.repaint_at.map_or(at, |old| old.min(at)));
            }
            UserEvent::Filters(update) => {
                if let Some(browser) = &mut self.browser {
                    browser.filters_updated(*update);
                }
            }
        }
    }

    fn new_events(&mut self, _: &ActiveEventLoop, _: StartCause) {
        let now = Instant::now();
        if self.repaint_at.is_some_and(|at| at <= now) {
            self.repaint_at = None;
            if let Some(browser) = &self.browser {
                browser.window.request_redraw();
            }
        }
        if self.save_at.is_some_and(|at| at <= now) {
            self.save();
        }
    }

    /// Sleeps until something happens. An idle Kanso uses no CPU.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let next = [self.repaint_at, self.save_at].into_iter().flatten().min();
        event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(browser) = &mut self.browser else {
            return;
        };

        // A drag may go past the edge of the window. It keeps the pointer until
        // the button is released, or that release would be lost.
        match &event {
            WindowEvent::CursorLeft { device_id } if browser.pointer.buttons_down > 0 => {
                browser.pointer.left = Some(*device_id);
                return;
            }
            WindowEvent::CursorMoved { position, .. } => {
                let size = browser.window.inner_size();
                let inside = (0.0..f64::from(size.width)).contains(&position.x)
                    && (0.0..f64::from(size.height)).contains(&position.y);
                if inside {
                    browser.pointer.left = None;
                }
            }
            _ => {}
        }

        // egui sees everything but the typing meant for a page, or Tab and the
        // arrows would also move its own focus.
        let for_page =
            matches!(event, WindowEvent::KeyboardInput { .. }) && !browser.has_keyboard();
        let mut redraw = !for_page
            && browser
                .egui
                .on_window_event(&browser.window, &event)
                .repaint;

        match event {
            WindowEvent::RedrawRequested => {
                self.redraw(event_loop);
                redraw = false;
            }
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    browser.context.resize(size);
                }
                self.remember_geometry();
            }
            WindowEvent::Moved(_) => self.remember_geometry(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                browser.engine.set_scale(scale_factor as f32);
                redraw = true;
            }
            WindowEvent::ThemeChanged(system) => {
                browser.set_theme(theme::from_system(Some(system)));
                redraw = true;
            }
            WindowEvent::Focused(focused) => {
                browser.window_focused = focused;
                redraw = true;
            }
            WindowEvent::ModifiersChanged(modifiers) => browser.modifiers = modifiers.state(),
            WindowEvent::CursorMoved { position, .. } => {
                let scale = browser.egui.egui_ctx.pixels_per_point();
                let at = egui::pos2(position.x as f32, position.y as f32) / scale;
                redraw = browser.pointer_moved(Some(at), &self.state);
            }
            WindowEvent::CursorLeft { .. } => {
                redraw = browser.pointer_moved(None, &self.state);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.press(state, button);
                if let Some(browser) = &mut self.browser
                    && browser.pointer.buttons_down == 0
                    && let Some(device_id) = browser.pointer.left.take()
                {
                    let id = browser.window.id();
                    let left = WindowEvent::CursorLeft { device_id };
                    self.window_event(event_loop, id, left);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some(at) = browser.pointer.at
                    && let Some(page) = browser.chrome.page_at(&browser.egui.egui_ctx, at)
                    && let Some(at) = browser.in_page(page.tab, at)
                {
                    let event = input::wheel(delta, at, browser.modifiers);
                    browser.engine.send(page.tab, event);
                    redraw = false;
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => self.key(&event, event_loop),
            _ => {}
        }

        if redraw && let Some(browser) = &self.browser {
            browser.window.request_redraw();
        }
        self.spin();
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.save();
        if let Some(mut browser) = self.browser.take() {
            // Off screen first: closing Servo takes a moment.
            browser.window.set_visible(false);
            let _ = browser.context.make_current();
            browser.egui.destroy();
        }
    }
}

fn at_least_one(size: PhysicalSize<u32>) -> PhysicalSize<u32> {
    PhysicalSize::new(size.width.max(1), size.height.max(1))
}

fn window_attributes(
    event_loop: &ActiveEventLoop,
    state: &BrowserState,
) -> winit::window::WindowAttributes {
    let attributes = Window::default_attributes()
        .with_title(format!("Kanso, {}", state.active().name))
        .with_min_inner_size(LogicalSize::new(480.0, 320.0))
        // Shown once it can be drawn, so it does not flash white.
        .with_visible(false);
    let Some(geometry) = state.window else {
        return attributes.with_inner_size(LogicalSize::new(1280.0, 820.0));
    };
    let attributes = attributes
        .with_inner_size(PhysicalSize::new(geometry.width, geometry.height))
        .with_maximized(geometry.maximized);

    // The screen it was on may be gone.
    let on_a_screen = event_loop.available_monitors().any(|monitor| {
        let (at, size) = (monitor.position(), monitor.size());
        (at.x..at.x + size.width as i32).contains(&(geometry.x + geometry.width as i32 / 2))
            && (at.y - 8..at.y + size.height as i32).contains(&geometry.y)
    });
    if on_a_screen {
        attributes.with_position(PhysicalPosition::new(geometry.x, geometry.y))
    } else {
        attributes
    }
}
