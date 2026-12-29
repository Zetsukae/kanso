//! Servo's callbacks. They run in the middle of Servo's own work, so they
//! only take notes; `Engine::spin` acts on them afterwards.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use servo::{
    CreateNewWebViewRequest, Cursor, LoadStatus, NavigationRequest, PermissionRequest,
    ServoDelegate, WebResourceLoad, WebView, WebViewDelegate,
};
use url::Url;
use winit::window::Window;

use super::PageId;
use super::shield::Shield;

pub enum Signal {
    Title(String),
    Address(Url),
    Closed,
    Crashed(String),
    Popup(CreateNewWebViewRequest),
}

pub struct Delegate {
    window: Rc<Window>,
    pub shield: Shield,
    signals: RefCell<Vec<(PageId, Signal)>>,
    new_frames: RefCell<HashSet<PageId>>,
}

impl Delegate {
    pub fn new(window: Rc<Window>) -> Self {
        Self {
            window,
            shield: Shield::default(),
            signals: RefCell::default(),
            new_frames: RefCell::default(),
        }
    }

    pub fn take_signals(&self) -> Vec<(PageId, Signal)> {
        self.signals.take()
    }

    pub fn take_new_frame(&self, id: PageId) -> bool {
        self.new_frames.borrow_mut().remove(&id)
    }

    pub fn forget(&self, id: PageId) {
        self.new_frames.borrow_mut().remove(&id);
        self.shield.forget(id);
    }

    fn note(&self, webview: &WebView, signal: Signal) {
        self.signals.borrow_mut().push((webview.id(), signal));
        self.window.request_redraw();
    }
}

impl WebViewDelegate for Delegate {
    fn notify_new_frame_ready(&self, webview: WebView) {
        self.new_frames.borrow_mut().insert(webview.id());
        self.window.request_redraw();
    }

    fn notify_page_title_changed(&self, webview: WebView, title: Option<String>) {
        self.note(&webview, Signal::Title(title.unwrap_or_default()));
    }

    fn notify_url_changed(&self, webview: WebView, url: Url) {
        self.shield.moved(webview.id(), &url);
        self.note(&webview, Signal::Address(url));
    }

    fn notify_load_status_changed(&self, _: WebView, _: LoadStatus) {
        self.window.request_redraw();
    }

    fn notify_cursor_changed(&self, _: WebView, _: Cursor) {
        self.window.request_redraw();
    }

    fn notify_closed(&self, webview: WebView) {
        self.note(&webview, Signal::Closed);
    }

    fn notify_crashed(&self, webview: WebView, reason: String, _: Option<String>) {
        self.note(&webview, Signal::Crashed(reason));
    }

    fn request_navigation(&self, webview: WebView, request: NavigationRequest) {
        // A web page must not open files of this computer.
        let from_file = webview.url().is_none_or(|u| u.scheme() == "file");
        if request.url.scheme() == "file" && !from_file {
            log::warn!("refused a link from the web to a local file");
            request.deny();
        } else {
            request.allow();
        }
    }

    fn request_create_new(&self, parent: WebView, request: CreateNewWebViewRequest) {
        self.note(&parent, Signal::Popup(request));
    }

    /// Nothing is granted until Kanso can ask the user.
    fn request_permission(&self, _: WebView, request: PermissionRequest) {
        request.deny();
    }

    /// Servo waits for the answer before it sends a request.
    fn load_web_resource(&self, webview: WebView, load: WebResourceLoad) {
        if self.shield.check(&webview, load) {
            self.window.request_redraw(); // For the count in the menu.
        }
    }
}

impl ServoDelegate for Delegate {
    fn load_web_resource(&self, load: WebResourceLoad) {
        self.shield.check_stray(load);
    }
}
