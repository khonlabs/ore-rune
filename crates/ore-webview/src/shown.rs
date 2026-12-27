//! A page in the system's web view, through `wry`: WKWebView on macOS, WebView2 on Windows.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use raw_window_handle::HasWindowHandle;
use wry::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
use wry::http::{HeaderValue, Request, Response, StatusCode};
use wry::{NewWindowResponse, RequestAsyncResponder, WebContext, WebView, WebViewBuilder};

use crate::origin::{self, HERE, Navigation, Route};
use crate::pictures::{Answer, Pictures, Reply};
use crate::said::{self, SCRIPT};
use crate::{Error, Page, PageEvent};

/// What a page tells Ore, on the UI thread.
type Told = Rc<dyn Fn(PageEvent)>;

/// The system's browser engine, which every page is opened in.
pub struct Engine {
    context: WebContext,
}

impl Engine {
    /// The engine, keeping what it needs to run in `data` where it keeps that on the disk, as WebView2
    /// does: beside the program where there is none. No page keeps anything there.
    pub fn new(data: Option<PathBuf>) -> Self {
        Self { context: WebContext::new(data) }
    }

    /// Shows `page` in a web view filling `parent` (a Rune `NativeView` the window has taken in),
    /// its pictures answered by `pictures`, telling `told` what happens in it.
    pub fn open(
        &mut self,
        parent: &impl HasWindowHandle,
        page: &Page,
        pictures: Arc<dyn Pictures>,
        told: impl Fn(PageEvent) + 'static,
    ) -> Result<WebPage, Error> {
        let told: Told = Rc::new(told);
        let html: Arc<str> = Arc::from(page.html());
        let policy = HERE.policy();
        let paper = page.paper();
        let builder = WebViewBuilder::new_with_web_context(&mut self.context)
            .with_asynchronous_custom_protocol(origin::SCHEME.to_owned(), move |_, request, responder| {
                serve(&request, &html, &policy, pictures.as_ref(), responder);
            })
            .with_url(HERE.page())
            .with_initialization_script(SCRIPT)
            .with_incognito(true)
            // The keyboard stays with what the person is doing, whatever opens.
            .with_focused(false)
            .with_background_color((paper.r, paper.g, paper.b, paper.a))
            .with_hotkeys_zoom(false)
            .with_back_forward_navigation_gestures(false)
            .with_ipc_handler({
                let told = told.clone();
                move |request| {
                    if let Some(event) = said::heard(request.body()) {
                        told(event);
                    }
                }
            })
            .with_navigation_handler({
                let told = told.clone();
                move |url| loads(&url, &told)
            })
            .with_new_window_req_handler({
                let told = told.clone();
                // A link that asks for a window of its own goes where any other does.
                move |url, _| {
                    loads(&url, &told);
                    NewWindowResponse::Deny
                }
            })
            .with_download_started_handler(|_, _| false)
            .with_drag_drop_handler(|_| true);
        fill(builder, told, parent).map(|view| WebPage { view }).map_err(failed)
    }
}

/// A page shown in a web view hosted in one of Ore's windows. It shows there until dropped.
pub struct WebPage {
    view: WebView,
}

impl WebPage {
    /// Draws the page's CSS pixels `scale` points each, as large as the person reads.
    pub fn set_scale(&self, scale: f32) -> Result<(), Error> {
        self.view.zoom(f64::from(scale)).map_err(failed)
    }

    /// Loads the page again, its pictures asked for afresh.
    pub fn reload(&self) -> Result<(), Error> {
        self.view.reload().map_err(failed)
    }
}

/// Whether the page goes to `url`: only where that is the page itself, loading. `told` hears of a link
/// the person followed.
fn loads(url: &str, told: &Told) -> bool {
    match HERE.navigation(url) {
        Navigation::Load => true,
        Navigation::Follow(href) => {
            told(PageEvent::Link(href));
            false
        }
        Navigation::Refuse => false,
    }
}

/// The view `builder` builds, filling `parent` however large that becomes, with what only this system's
/// is told: no script of the page's own, no link previews, and that it ended. Rune sizes what its host
/// holds, and WebKit's view is that itself.
#[cfg(target_os = "macos")]
fn fill(builder: WebViewBuilder<'_>, told: Told, parent: &impl HasWindowHandle) -> wry::Result<WebView> {
    use wry::WebViewBuilderExtDarwin;
    builder
        // What the page's document holds never runs; Ore's own script, not of it, does.
        .with_javascript_disabled()
        .with_allow_link_preview(false)
        .with_on_web_content_process_terminate_handler(move || told(PageEvent::Gone))
        .build_as_child(parent)
}

/// The view `builder` builds, filling `parent` however large that becomes, with what only this system's
/// is told: its own menus and keys off, and Ore's origin under `https:`. Rune sizes what its host holds,
/// which here is a window round WebView2's own: built to fill its parent, not as its child, wry has that
/// follow. WebView2 doesn't say when its process ends, and with scripts off it runs none of Ore's
/// either: the page's are kept from running by the policy it is served under
/// ([`Origin::policy`](crate::origin::Origin::policy)), and by there being none in it.
#[cfg(target_os = "windows")]
fn fill(builder: WebViewBuilder<'_>, _told: Told, parent: &impl HasWindowHandle) -> wry::Result<WebView> {
    use wry::WebViewBuilderExtWindows;
    builder.with_default_context_menus(false).with_browser_accelerator_keys(false).with_https_scheme(true).build(parent)
}

/// Answers `request` to Ore's origin with the page `html` under `policy`, a picture from
/// `pictures`, or nothing.
fn serve(
    request: &Request<Vec<u8>>,
    html: &str,
    policy: &str,
    pictures: &dyn Pictures,
    responder: RequestAsyncResponder,
) {
    let send = move |reply: Reply| responder.respond(response(reply));
    match origin::route(request.method().as_str(), request.uri().path()) {
        Some(Route::Page) => send(Reply::page(html, policy.to_owned())),
        Some(Route::Picture(id)) => pictures.picture(id, Answer::new(move |served| send(Reply::from(served)))),
        None => send(Reply::missing()),
    }
}

/// `reply` as the web view reads it: never sniffed for another type, never kept.
fn response(reply: Reply) -> Response<Vec<u8>> {
    let mut response = Response::new(reply.body);
    *response.status_mut() = StatusCode::from_u16(reply.status).unwrap_or(StatusCode::NOT_FOUND);
    let headers = response.headers_mut();
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let typed = [(CONTENT_TYPE, reply.content_type), (CONTENT_SECURITY_POLICY, reply.policy)];
    for (name, value) in typed {
        if let Some(value) = value.and_then(|value| HeaderValue::try_from(value).ok()) {
            headers.insert(name, value);
        }
    }
    response
}

fn failed(error: wry::Error) -> Error {
    Error::Failed(error.to_string())
}
