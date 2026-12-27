//! The system's web view, through `wry`: WKWebView on macOS, WebView2 on Windows.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use raw_window_handle::HasWindowHandle;
use wry::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
use wry::http::{HeaderValue, Request, Response, StatusCode};
use wry::{NewWindowResponse, RequestAsyncResponder, WebContext, WebViewBuilder};

use crate::origin::{self, HERE, Navigation, Route};
use crate::pictures::{Answer, Pictures, Reply};
use crate::said::{self, SCRIPT};
use crate::{Error, Page, PageEvent, PageId, ViewEvent};

/// Whom a view tells what happens in it, on the UI thread.
type Told = Rc<dyn Fn(ViewEvent)>;

/// The system's browser engine, which every view is opened in.
pub struct Engine {
    context: WebContext,
}

impl Engine {
    /// The engine, keeping what it needs to run in `data` where it keeps that on the disk, as WebView2
    /// does: beside the program where there is none. No page keeps anything there.
    pub fn new(data: Option<PathBuf>) -> Self {
        Self { context: WebContext::new(data) }
    }

    /// A web view filling `parent` (a Rune `NativeView` the window has taken in), for one page after
    /// another ([`WebView::show`]), their pictures answered by `pictures`, telling `told` what happens in
    /// it. It holds the thread up for some frames: the engine makes one on the UI thread alone. It is
    /// given the empty page at once, so that the process to show the next in is up by then.
    pub fn open(
        &mut self,
        parent: &impl HasWindowHandle,
        pictures: Arc<dyn Pictures>,
        told: impl Fn(ViewEvent) + 'static,
    ) -> Result<WebView, Error> {
        let told: Told = Rc::new(told);
        let given = Given::default();
        let policy = HERE.policy();
        let builder = WebViewBuilder::new_with_web_context(&mut self.context)
            .with_asynchronous_custom_protocol(origin::SCHEME.to_owned(), {
                let given = given.clone();
                move |_, request, responder| serve(&request, &given, &policy, pictures.as_ref(), responder)
            })
            .with_url(HERE.blank())
            .with_initialization_script(SCRIPT)
            .with_incognito(true)
            // The keyboard stays with what the person is doing, whatever opens.
            .with_focused(false)
            .with_hotkeys_zoom(false)
            .with_back_forward_navigation_gestures(false)
            .with_ipc_handler({
                let told = told.clone();
                move |request| {
                    if let Some((page, event)) = said::heard(&request.uri().to_string(), request.body()) {
                        told(ViewEvent::Page(page, event));
                    }
                }
            })
            .with_navigation_handler({
                let (given, told) = (given.clone(), told.clone());
                move |url| loads(&url, &given, &told)
            })
            .with_new_window_req_handler({
                let (given, told) = (given.clone(), told.clone());
                // A link that asks for a window of its own goes where any other does.
                move |url, _| {
                    loads(&url, &given, &told);
                    NewWindowResponse::Deny
                }
            })
            .with_download_started_handler(|_, _| false)
            .with_drag_drop_handler(|_| true);
        fill(builder, told, parent).map(|view| WebView { view, given }).map_err(failed)
    }
}

/// A web view hosted in one of Ore's windows, there until dropped.
pub struct WebView {
    view: wry::WebView,
    given: Given,
}

impl WebView {
    /// Shows `page` in place of what it showed.
    pub fn show(&self, page: &Page) -> Result<(), Error> {
        let paper = page.paper();
        self.given.set(page.clone());
        self.view.set_background_color((paper.r, paper.g, paper.b, paper.a)).map_err(failed)?;
        self.view.load_url(&HERE.page(page.id())).map_err(failed)
    }

    /// Draws its pages' CSS pixels `scale` points each, as large as the person reads.
    pub fn set_scale(&self, scale: f32) -> Result<(), Error> {
        self.view.zoom(f64::from(scale)).map_err(failed)
    }
}

/// The page a view was given last, for what the engine asks of it; none before the first.
#[derive(Clone, Default)]
struct Given(Arc<Mutex<Option<Page>>>);

impl Given {
    fn set(&self, page: Page) {
        *self.page() = Some(page);
    }

    fn id(&self) -> Option<PageId> {
        self.page().as_ref().map(Page::id)
    }

    /// The page, whole whatever became of who held it: it is only ever put in whole.
    fn page(&self) -> MutexGuard<'_, Option<Page>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether the view goes to `url`: only where that is the page it was `given`, loading. `told` hears of a
/// link the person followed there.
fn loads(url: &str, given: &Given, told: &Told) -> bool {
    let page = given.id();
    match (HERE.navigation(page, url), page) {
        (Navigation::Load, _) => true,
        (Navigation::Follow(href), Some(page)) => {
            told(ViewEvent::Page(page, PageEvent::Link(href)));
            false
        }
        _ => false,
    }
}

/// The view `builder` builds, filling `parent` however large that becomes, with what only this system's
/// is told: no script of the page's own, no link previews, and that it ended. Rune sizes what its host
/// holds, and WebKit's view is that itself.
#[cfg(target_os = "macos")]
fn fill(builder: WebViewBuilder<'_>, told: Told, parent: &impl HasWindowHandle) -> wry::Result<wry::WebView> {
    use wry::WebViewBuilderExtDarwin;
    builder
        // What the page's document holds never runs; Ore's own script, not of it, does.
        .with_javascript_disabled()
        .with_allow_link_preview(false)
        .with_on_web_content_process_terminate_handler(move || told(ViewEvent::Gone))
        .build_as_child(parent)
}

/// The view `builder` builds, filling `parent` however large that becomes, with what only this system's
/// is told: its own menus and keys off, and Ore's origin under `https:`. Rune sizes what its host holds,
/// which here is a window round WebView2's own: built to fill its parent, not as its child, wry has that
/// follow. WebView2 doesn't say when its process ends, and with scripts off it runs none of Ore's
/// either: the page's are kept from running by the policy it is served under
/// ([`Origin::policy`](crate::origin::Origin::policy)), and by there being none in it.
#[cfg(target_os = "windows")]
fn fill(builder: WebViewBuilder<'_>, _told: Told, parent: &impl HasWindowHandle) -> wry::Result<wry::WebView> {
    use wry::WebViewBuilderExtWindows;
    builder.with_default_context_menus(false).with_browser_accelerator_keys(false).with_https_scheme(true).build(parent)
}

/// Answers `request` to Ore's origin: with the page the view was `given`, under `policy`, a picture of it
/// from `pictures`, or nothing, as for what a page it no longer shows still asks for.
fn serve(
    request: &Request<Vec<u8>>,
    given: &Given,
    policy: &str,
    pictures: &dyn Pictures,
    responder: RequestAsyncResponder,
) {
    let send = move |reply: Reply| responder.respond(response(reply));
    let page = given.page().clone();
    match (origin::route(request.method().as_str(), request.uri().path()), page) {
        (Some(Route::Blank), _) => send(Reply::page("<!DOCTYPE html>", policy.to_owned())),
        (Some(Route::Page(id)), Some(page)) if id == page.id() => send(Reply::page(page.html(), policy.to_owned())),
        (Some(Route::Picture(of, id)), Some(page)) if of == page.id() => {
            pictures.picture(of, id, Answer::new(move |served| send(Reply::from(served))));
        }
        _ => send(Reply::missing()),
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
