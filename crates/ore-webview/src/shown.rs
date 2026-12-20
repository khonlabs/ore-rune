//! A page in the system's web view, through `wry`: WKWebView on macOS, WebView2 on Windows.

use std::rc::Rc;
use std::sync::Arc;

use raw_window_handle::HasWindowHandle;
use wry::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
use wry::http::{HeaderValue, Request, Response, StatusCode};
use wry::{NewWindowResponse, RequestAsyncResponder, WebViewBuilder};

use crate::origin::{self, HERE, Navigation, Route};
use crate::pictures::{Answer, Pictures, Reply};
use crate::said::{self, SCRIPT};
use crate::{Error, Page, PageEvent};

/// What a page tells Ore, on the UI thread.
type Told = Rc<dyn Fn(PageEvent)>;

/// A page shown in a web view hosted in one of Ore's windows. It shows there until dropped.
pub struct WebPage {
    view: wry::WebView,
}

impl WebPage {
    /// Shows `page` in a web view filling `parent` (a Rune `NativeView` the window has taken in),
    /// its pictures answered by `pictures`, telling `told` what happens in it.
    pub fn open(
        parent: &impl HasWindowHandle,
        page: &Page,
        pictures: Arc<dyn Pictures>,
        told: impl Fn(PageEvent) + 'static,
    ) -> Result<Self, Error> {
        let told: Told = Rc::new(told);
        let html: Arc<str> = Arc::from(page.html());
        let policy = HERE.policy();
        let paper = page.paper();
        let builder = WebViewBuilder::new()
            .with_asynchronous_custom_protocol(origin::SCHEME.to_owned(), move |_, request, responder| {
                serve(&request, &html, &policy, pictures.as_ref(), responder);
            })
            .with_url(HERE.page())
            .with_initialization_script(SCRIPT)
            .with_javascript_disabled()
            .with_incognito(true)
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
                move |url| match HERE.navigation(&url) {
                    Navigation::Load => true,
                    Navigation::Follow(href) => {
                        told(PageEvent::Link(href));
                        false
                    }
                    Navigation::Refuse => false,
                }
            })
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_drag_drop_handler(|_| true);
        let view = system(builder, told).build_as_child(parent).map_err(failed)?;
        Ok(Self { view })
    }

    /// Lays the page out at `zoom` ([`crate::zoom`]): its CSS pixels that many points.
    pub fn set_zoom(&self, zoom: f32) -> Result<(), Error> {
        self.view.zoom(f64::from(zoom)).map_err(failed)
    }
}

/// What only this system's web view is told: no link previews, and that it ended.
#[cfg(target_os = "macos")]
fn system(builder: WebViewBuilder<'_>, told: Told) -> WebViewBuilder<'_> {
    use wry::WebViewBuilderExtDarwin;
    builder.with_allow_link_preview(false).with_on_web_content_process_terminate_handler(move || told(PageEvent::Gone))
}

/// What only this system's web view is told: its own menus and keys off, and Ore's origin under
/// `https:`. WebView2 doesn't say when its process ends.
#[cfg(target_os = "windows")]
fn system(builder: WebViewBuilder<'_>, _told: Told) -> WebViewBuilder<'_> {
    use wry::WebViewBuilderExtWindows;
    builder.with_default_context_menus(false).with_browser_accelerator_keys(false).with_https_scheme(true)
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
