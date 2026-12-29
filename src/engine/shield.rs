//! Applies the filter lists to pages: refuses requests, hides what is left.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use content_security_policy::Destination;
use http::{HeaderMap, HeaderValue, StatusCode, header};
use servo::user_contents::UserStyleSheet;
use servo::{
    UserContentManager, WebResourceLoad, WebResourceRequest, WebResourceResponse, WebView,
};
use url::Url;

use super::PageId;
use crate::net::blocker::{Blocker, Generic};
use crate::state::Blocking;

#[derive(Default)]
pub struct Shield {
    settings: RefCell<Settings>,
    pages: RefCell<HashMap<PageId, Page>>,
}

#[derive(Default)]
struct Settings {
    blocker: Option<Rc<Blocker>>,
    /// Made once and shared: it holds thousands of rules.
    generic: Option<Rc<UserStyleSheet>>,
    blocking: Blocking,
}

struct Page {
    /// What is in the address bar, or about to be. It decides which requests
    /// are third-party and which site's settings count, also in frames.
    address: Url,
    blocked: u32,
    sheets: Sheets,
}

#[derive(Default)]
struct Sheets {
    generic: Option<Rc<UserStyleSheet>>,
    specific: Option<Rc<UserStyleSheet>>,
}

impl Shield {
    pub fn set_blocker(&self, blocker: Option<Rc<Blocker>>) {
        let mut settings = self.settings.borrow_mut();
        settings.generic = blocker.as_ref().map(|b| sheet(b.generic_sheet()));
        settings.blocker = blocker;
    }

    pub fn set_blocking(&self, blocking: Blocking) {
        self.settings.borrow_mut().blocking = blocking;
    }

    pub fn add(&self, id: PageId) {
        let page = Page {
            address: Url::parse("about:blank").expect("a valid address"),
            blocked: 0,
            sheets: Sheets::default(),
        };
        self.pages.borrow_mut().insert(id, page);
    }

    pub fn forget(&self, id: PageId) {
        self.pages.borrow_mut().remove(&id);
    }

    /// Going back and forward may show a page again without any request.
    pub fn moved(&self, id: PageId, address: &Url) {
        if let Some(page) = self.pages.borrow_mut().get_mut(&id) {
            page.address.clone_from(address);
        }
    }

    /// How many requests of the page were refused.
    pub fn blocked(&self, id: PageId) -> u32 {
        self.pages.borrow().get(&id).map_or(0, |p| p.blocked)
    }

    /// Every request comes by here before it is sent. Returns whether it was
    /// refused. Dropping `load` lets it through.
    ///
    /// The style sheets go through `webview`. Keeping its content manager here
    /// would keep Servo alive for ever, and it writes the cookies as it ends.
    pub fn check(&self, webview: &WebView, load: WebResourceLoad) -> bool {
        let settings = self.settings.borrow();
        let mut pages = self.pages.borrow_mut();
        let Some(page) = pages.get_mut(&webview.id()) else {
            return false;
        };
        let request = load.request();
        let is_page = request.is_for_main_frame;
        if is_page {
            // The new document picks up the style sheets that are there when
            // the answer comes, so this is the moment to change them.
            page.address = request.url.as_url().clone();
            page.blocked = 0;
            if let Some(contents) = webview.user_content_manager() {
                page.sheets
                    .replace(settings.sheets_for(&page.address), &contents);
            }
        }
        if !settings.refuses(request, &page.address) {
            return false;
        }
        page.blocked += 1;
        if is_page {
            explain(load);
        } else {
            refuse(load);
        }
        true
    }

    /// The same for requests that Servo does not tie to a page, as those of
    /// some workers.
    pub fn check_stray(&self, load: WebResourceLoad) {
        let source = load.request().referrer_url.clone();
        if let Some(source) = source
            && self
                .settings
                .borrow()
                .refuses(load.request(), source.as_url())
        {
            refuse(load);
        }
    }
}

impl Settings {
    fn active_on(&self, page: &Url) -> Option<&Rc<Blocker>> {
        self.blocker
            .as_ref()
            .filter(|_| self.blocking.is_on_for(page))
    }

    fn refuses(&self, request: &WebResourceRequest, page: &Url) -> bool {
        // A window opened by a script has no address of its own.
        let referrer = request.referrer_url.as_ref().map(|r| r.as_url());
        let page = if page.has_host() {
            page
        } else {
            referrer.unwrap_or(page)
        };
        self.active_on(page).is_some_and(|blocker| {
            let method = request.method.as_str();
            blocker.blocks(request.url.as_url(), page, kind(request), method)
        })
    }

    fn sheets_for(&self, page: &Url) -> Sheets {
        let Some(blocker) = self.active_on(page) else {
            return Sheets::default();
        };
        let hiding = blocker.hiding(page);
        Sheets {
            generic: match hiding.generic {
                Generic::Shared => self.generic.clone(),
                Generic::Reduced(css) => Some(sheet(css)),
                Generic::None => None,
            },
            specific: (!hiding.specific.is_empty()).then(|| sheet(hiding.specific)),
        }
    }
}

impl Sheets {
    fn replace(&mut self, new: Self, contents: &UserContentManager) {
        change(contents, &mut self.generic, new.generic);
        change(contents, &mut self.specific, new.specific);
    }
}

/// Servo reads all sheets of the page again at each change, so nothing is
/// sent when the next page of a site looks like the last one.
fn change(
    contents: &UserContentManager,
    old: &mut Option<Rc<UserStyleSheet>>,
    new: Option<Rc<UserStyleSheet>>,
) {
    if old.as_ref().map(|s| s.source()) == new.as_ref().map(|s| s.source()) {
        return;
    }
    if let Some(old) = old.take() {
        contents.remove_stylesheet(old);
    }
    if let Some(new) = &new {
        contents.add_stylesheet(new.clone());
    }
    *old = new;
}

fn sheet(css: String) -> Rc<UserStyleSheet> {
    let address = Url::parse("kanso:filters").expect("a valid address");
    Rc::new(UserStyleSheet::new(css, address))
}

/// The request types of the filter lists.
fn kind(request: &WebResourceRequest) -> &'static str {
    if request.headers.contains_key(header::SEC_WEBSOCKET_KEY) {
        return "websocket";
    }
    if request.headers.contains_key("ping-to") {
        return "ping";
    }
    match request.destination {
        Destination::Document => "main_frame",
        Destination::Frame | Destination::IFrame => "sub_frame",
        Destination::Audio | Destination::Video | Destination::Track => "media",
        Destination::Image => "image",
        Destination::Font => "font",
        Destination::Style => "stylesheet",
        Destination::Object | Destination::Embed => "object",
        Destination::Report => "csp_report",
        Destination::Script
        | Destination::Worker
        | Destination::SharedWorker
        | Destination::ServiceWorker
        | Destination::AudioWorklet
        | Destination::PaintWorklet => "script",
        // `fetch`, `XMLHttpRequest` and `sendBeacon` have no destination.
        Destination::None | Destination::Json | Destination::Text => "xmlhttprequest",
        Destination::Manifest | Destination::WebIdentity | Destination::Xslt => "other",
    }
}

/// The page sees a network error, as if the server was not there.
fn refuse(load: WebResourceLoad) {
    // Servo takes an error in a frame for a navigation that was given up, and
    // the page around it would never finish loading.
    if kind(load.request()) == "sub_frame" {
        return answer(load, StatusCode::OK, "<!doctype html>".to_owned());
    }
    let response = WebResourceResponse::new(load.request().url.as_url().clone());
    load.intercept(response).cancel();
}

/// Shown in place of a page that a list calls harmful.
fn explain(load: WebResourceLoad) {
    let host = load.request().url.host_str().unwrap_or("?");
    let html = include_str!("blocked.html").replace("{host}", host);
    answer(load, StatusCode::FORBIDDEN, html);
}

fn answer(load: WebResourceLoad, status: StatusCode, html: String) {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    // Once the user allows the site, it must not come from the cache.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let response = WebResourceResponse::new(load.request().url.as_url().clone())
        .headers(headers)
        .status_code(status);
    let mut load = load.intercept(response);
    load.send_body_data(html.into_bytes());
    load.finish();
}
