//! The pages the reader shows as their senders laid them out, each in a web view of its own
//! ([`ore_webview`]) in a host the reader places where the page goes ([`OriginalView`]).
//!
//! A page is made safe from its message's HTML on a worker, for how it is read: the colour scheme
//! the window reads it in, the paper, ink and type the reader would draw it in, and whether its
//! pictures on the web load. Read otherwise, it is made again. It opens once the window has taken
//! its host in, and shows once laid out, as tall as it is and shrunk to fit its pane. Until then,
//! and for good once no web view can show it, the reader draws it ([`state`]).
//!
//! A page's pictures come from the message's body ([`Bodies::picture_bytes`]), those on the web
//! only where they load for it; a request waits for a picture still on its way, and is answered
//! with nothing for one not to be had. A link the person follows in a page is checked as one in
//! its drawing is, and its menu is its drawing's too. A page is let go of once its message no
//! longer shows.

mod state;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use ore_core::document::{ColorScheme, Href, ImageSource, SourceId};
use ore_core::{Body, MessageId};
use ore_feature_reader::{self as reader, OriginalPlace, OriginalView};
use ore_webview::{Answer, Error, Look, Page, PageEvent, Pictures, WebPage};
use rune::{NativeView, PointerPress, Tx};

use super::App;
use super::bodies::{Bodies, PictureBytes};
use super::wake::Wake;
use super::workers::Workers;
use state::{Effect, Event, Reading, Room, Shows, State, step};

/// The most pages made safe at once.
const PREPARED_AT_ONCE: usize = 2;

/// What shows a page: the system's web view, or a stand-in in tests.
pub(crate) trait Views {
    type View;

    /// Whether the window has taken `host` in, so a page opens in it.
    fn is_hosted(&self, host: &NativeView) -> bool;

    /// Opens `page` in `host`, its pictures from `pictures`, telling `told` what happens in it.
    fn open(
        &self,
        host: &NativeView,
        page: &Page,
        pictures: Arc<dyn Pictures>,
        told: impl Fn(PageEvent) + 'static,
    ) -> Result<Self::View, Error>;

    /// Lays `view` out at `zoom`.
    fn zoom(&self, view: &Self::View, zoom: f32) -> Result<(), Error>;
}

/// The system's web view.
#[derive(Default)]
pub(crate) struct System;

impl Views for System {
    type View = WebPage;

    fn is_hosted(&self, host: &NativeView) -> bool {
        host.in_window()
    }

    fn open(
        &self,
        host: &NativeView,
        page: &Page,
        pictures: Arc<dyn Pictures>,
        told: impl Fn(PageEvent) + 'static,
    ) -> Result<WebPage, Error> {
        WebPage::open(host, page, pictures, told)
    }

    fn zoom(&self, view: &WebPage, zoom: f32) -> Result<(), Error> {
        view.set_zoom(zoom)
    }
}

pub(crate) struct WebPages<S: Views = System> {
    views: S,
    pages: HashMap<MessageId, Kept<S::View>>,
    /// Where the reader placed each page and how it reads it, as it last said.
    placed: HashMap<MessageId, (Look, [f32; 4])>,
    /// How many web views have opened: each is named by its number.
    opened: u64,
    preparer: Workers<Job, Prepared>,
    said_out: Sender<Said>,
    said_in: Receiver<Said>,
    asked_out: Sender<Asked>,
    asked_in: Receiver<Asked>,
    /// The pictures asked for that are on their way.
    waiting: Vec<Asked>,
    wake: Wake,
}

/// One message's page: its host, where it is, and how far it has come.
struct Kept<V> {
    /// The body it is made from: its message read again may say otherwise.
    body: Arc<Body>,
    host: NativeView,
    room: Room,
    state: State<V>,
}

/// A page to make safe: the HTML of `message`'s `body` with its document's pictures, `sources`,
/// read so.
struct Job {
    message: MessageId,
    reading: Reading,
    body: Arc<Body>,
    sources: Vec<ImageSource>,
}

/// A page made safe.
struct Prepared {
    message: MessageId,
    reading: Reading,
    /// What it was made from.
    body: Arc<Body>,
    page: Page,
    sources: Vec<ImageSource>,
}

/// What the `number`th web view, showing `message`'s page, said.
struct Said {
    message: MessageId,
    number: u64,
    event: PageEvent,
}

/// A request of the `number`th web view, showing `message`'s page, for its picture `id`.
struct Asked {
    message: MessageId,
    number: u64,
    id: SourceId,
    answer: Answer,
}

/// What a page asks of the app.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Heard {
    /// The person followed a link to `href` in `message`'s page, read in a `window` of that scheme.
    Follow { message: MessageId, window: ColorScheme, href: Href },
    /// The person asked for `message`'s menu at `at`, over `picture` if on one.
    Menu { message: MessageId, picture: Option<ImageSource>, at: PointerPress },
    /// A page couldn't open, for this reason.
    Failed(Error),
}

/// Where a web view's requests for pictures go: to the app, which answers them as it can.
struct Asking {
    message: MessageId,
    number: u64,
    out: Sender<Asked>,
    wake: Wake,
}

impl Pictures for Asking {
    fn picture(&self, id: SourceId, answer: Answer) {
        let asked = Asked { message: self.message, number: self.number, id, answer };
        // Sending fails only once the app has gone: the answer, dropped, says there is nothing.
        if self.out.send(asked).is_ok() {
            self.wake.wake();
        }
    }
}

impl<S: Views + Default> WebPages<S> {
    /// Pages shown in `S`'s web views, waking the window through `wake` when a worker or a web
    /// view has something for it.
    pub(crate) fn new(wake: Wake) -> Self {
        let (said_out, said_in) = mpsc::channel();
        let (asked_out, asked_in) = mpsc::channel();
        Self {
            views: S::default(),
            pages: HashMap::new(),
            placed: HashMap::new(),
            opened: 0,
            preparer: Workers::new("ore-make-page", PREPARED_AT_ONCE, wake.clone(), prepare),
            said_out,
            said_in,
            asked_out,
            asked_in,
            waiting: Vec::new(),
            wake,
        }
    }
}

impl<S: Views> WebPages<S> {
    /// The reader placed `message`'s page at `frame`, read in `look`.
    pub(crate) fn place(&mut self, message: MessageId, look: Look, frame: [f32; 4]) {
        self.placed.insert(message, (look, frame));
    }

    /// How `message`'s page shows.
    pub(crate) fn original(&self, message: MessageId) -> OriginalView<'_> {
        let Some(kept) = self.pages.get(&message) else { return OriginalView::Drawn };
        match kept.state.shows() {
            Shows::Drawing => OriginalView::Drawn,
            Shows::Loading => OriginalView::Loading(&kept.host),
            Shows::Page { height } => OriginalView::Shown { view: &kept.host, height },
        }
    }

    /// Brings the pages of the `shown` messages up to date, read at text `scale`, their pictures
    /// on the web loading where `remote` says, from `bodies`: takes in what workers and web views
    /// finished, makes each page placed, opens those whose host the window took in, answers the
    /// pictures asked for, and lets go of the pages no longer shown. True when what the reader
    /// shows changed, with what the pages asked of the app.
    pub(crate) fn refresh(
        &mut self,
        bodies: &mut Bodies,
        shown: &[MessageId],
        scale: f32,
        remote: impl Fn(MessageId) -> bool,
    ) -> (bool, Vec<Heard>) {
        let mut changed = false;
        let mut heard = Vec::new();
        self.let_go(|message| shown.contains(&message));
        let placed: Vec<(MessageId, Look, [f32; 4])> =
            self.placed.iter().map(|(message, (look, frame))| (*message, *look, *frame)).collect();
        for (message, look, frame) in placed {
            let (reading, room) = (Reading { look, remote: remote(message) }, Room { frame, scale });
            changed |= self.want(bodies, message, reading, room, &mut heard);
        }
        let prepared: Vec<Prepared> = self.preparer.finished().collect();
        for Prepared { message, reading, body, page, sources } in prepared {
            if !self.is_made_from(message, &body) {
                continue;
            }
            bodies.name_pictures(message, &sources);
            changed |= self.step(bodies, message, Event::Prepared { reading, page, sources }, &mut heard);
        }
        changed |= self.open(bodies, &mut heard);
        while let Ok(Said { message, number, event }) = self.said_in.try_recv() {
            changed |= self.step(bodies, message, Event::Said { number, event }, &mut heard);
        }
        self.answer(bodies);
        (changed, heard)
    }

    /// The reader shows `message`'s page read as `reading`, in `room`: made, or made again, as
    /// that asks. True when what it shows changed.
    fn want(
        &mut self,
        bodies: &Bodies,
        message: MessageId,
        reading: Reading,
        room: Room,
        heard: &mut Vec<Heard>,
    ) -> bool {
        let body = bodies.page(message).map(|(body, _)| body);
        if body.is_some_and(|body| !self.is_made_from(message, body)) {
            self.pages.remove(&message);
        }
        let Some(kept) = self.pages.get_mut(&message) else {
            // Made once its body is read.
            let Some(body) = body.cloned() else { return false };
            let (state, effects) = State::new(reading);
            self.pages.insert(message, Kept { body, host: NativeView::new(), room, state });
            return self.apply(bodies, message, effects, heard);
        };
        let moved = kept.room != room;
        kept.room = room;
        let mut changed = moved && self.step(bodies, message, Event::Moved, heard);
        changed |= self.step(bodies, message, Event::Wanted(reading), heard);
        changed
    }

    /// Whether `message`'s page is there, made from `body`.
    fn is_made_from(&self, message: MessageId, body: &Arc<Body>) -> bool {
        self.pages.get(&message).is_some_and(|kept| Arc::ptr_eq(&kept.body, body))
    }

    /// Opens each page ready whose host the window took in. True when what the reader shows
    /// changed.
    fn open(&mut self, bodies: &Bodies, heard: &mut Vec<Heard>) -> bool {
        let mut changed = false;
        let ready: Vec<MessageId> = self
            .pages
            .iter()
            .filter(|(_, kept)| kept.state.page_to_open().is_some() && self.views.is_hosted(&kept.host))
            .map(|(message, _)| *message)
            .collect();
        for message in ready {
            let Some(kept) = self.pages.get(&message) else { continue };
            let Some(page) = kept.state.page_to_open() else { continue };
            self.opened += 1;
            let number = self.opened;
            let pictures = Arc::new(Asking { message, number, out: self.asked_out.clone(), wake: self.wake.clone() });
            let (out, wake) = (self.said_out.clone(), self.wake.clone());
            let told = move |event| {
                // Sending fails only once the app has gone, and with it anyone to tell.
                if out.send(Said { message, number, event }).is_ok() {
                    wake.wake();
                }
            };
            let view = self.views.open(&kept.host, page, pictures, told);
            changed |= self.step(bodies, message, Event::Opened { number, view }, heard);
        }
        changed
    }

    /// Moves `message`'s page on by `event`, and does what that asks. True when what the reader
    /// shows changed.
    fn step(&mut self, bodies: &Bodies, message: MessageId, event: Event<S::View>, heard: &mut Vec<Heard>) -> bool {
        let Some(kept) = self.pages.get_mut(&message) else { return false };
        let effects = step(&mut kept.state, kept.room, event);
        self.apply(bodies, message, effects, heard)
    }

    /// Does what a step of `message`'s page asked. True when what the reader shows changed.
    fn apply(&mut self, bodies: &Bodies, message: MessageId, effects: Vec<Effect>, heard: &mut Vec<Heard>) -> bool {
        let mut changed = false;
        for effect in effects {
            match effect {
                Effect::Prepare(reading) => changed |= self.prepare(bodies, message, reading, heard),
                Effect::Zoom(zoom) => {
                    let opened = self.pages.get(&message).and_then(|kept| kept.state.opened());
                    if let Some(Err(why)) = opened.map(|opened| self.views.zoom(&opened.view, zoom)) {
                        heard.push(Heard::Failed(why));
                    }
                }
                Effect::Redraw => changed = true,
                Effect::Failed(why) => heard.push(Heard::Failed(why)),
                Effect::Follow { href, window } => heard.push(Heard::Follow { message, window, href }),
                Effect::Menu { x, y, picture } => {
                    heard.push(Heard::Menu { message, picture, at: PointerPress { x, y } });
                }
            }
        }
        changed
    }

    /// Has a worker make `message`'s page safe for `reading`; with none to, its drawing shows for
    /// good instead. True when what the reader shows changed.
    fn prepare(&mut self, bodies: &Bodies, message: MessageId, reading: Reading, heard: &mut Vec<Heard>) -> bool {
        let job = bodies.page(message).map(|(body, document)| Job {
            message,
            reading,
            body: body.clone(),
            sources: document.sources().to_vec(),
        });
        match job.map(|job| self.preparer.ask(job)) {
            Some(Ok(())) => false,
            Some(Err(_)) | None => self.step(bodies, message, Event::Unprepared, heard),
        }
    }

    /// Answers each picture asked for that has come, or is not to be had; the rest wait.
    fn answer(&mut self, bodies: &Bodies) {
        let asked: Vec<Asked> = self.waiting.drain(..).chain(self.asked_in.try_iter()).collect();
        for asked in asked {
            match self.picture(bodies, &asked) {
                PictureBytes::Coming => self.waiting.push(asked),
                PictureBytes::Here(bytes) => asked.answer.picture(bytes),
                // Dropped, the answer says there is none.
                PictureBytes::Missing => {}
            }
        }
    }

    /// How far the picture `asked` for has come: not to be had once the page that asked is let
    /// go of or made again, when it names no such picture, or for one on the web where those
    /// don't load.
    fn picture<'b>(&self, bodies: &'b Bodies, asked: &Asked) -> PictureBytes<'b> {
        let Some(state) = self.pages.get(&asked.message).map(|kept| &kept.state) else { return PictureBytes::Missing };
        let (Some(opened), Some(reading)) = (state.opened(), state.reading()) else { return PictureBytes::Missing };
        let source = opened.sources.get(asked.id.index()).filter(|_| opened.number == asked.number);
        match source {
            Some(ImageSource::Remote(_)) if !reading.remote => PictureBytes::Missing,
            Some(_) => bodies.picture_bytes(asked.message, asked.id),
            None => PictureBytes::Missing,
        }
    }

    /// Lets go of every page `wanted` doesn't pick, with its web view and what it waits for.
    fn let_go(&mut self, wanted: impl Fn(MessageId) -> bool) {
        self.pages.retain(|message, _| wanted(*message));
        self.placed.retain(|message, _| wanted(*message));
        self.preparer.drop_waiting(|job| !wanted(job.message));
    }
}

/// `job`'s page made safe, as its worker makes it.
fn prepare(job: Job) -> Prepared {
    let Job { message, reading, body, sources } = job;
    let scheme = reading.look.scheme;
    let html = body.html.as_deref().unwrap_or_default();
    let original = ore_mime::document::original(html, scheme, &sources, ore_webview::picture_address);
    let page = Page::new(&original, &reading.look);
    Prepared { message, reading, body, page, sources: original.sources }
}

impl App {
    /// The reader placed `message`'s page as its sender laid it out, as `place` says: read in the
    /// colour scheme the window reads its document in.
    pub(crate) fn place_original(&mut self, message: MessageId, place: OriginalPlace) {
        let Some(document) = self.bodies.reading(message).document() else { return };
        let scheme = document.in_window(place.window).color_scheme().unwrap_or(place.window);
        let look = Look { scheme, paper: place.paper, ink: place.ink, text_size: place.text_size };
        self.web_pages.place(message, look, place.frame);
    }

    /// Brings the pages the reader shows as their senders laid them out up to date, and follows
    /// what they ask: a link, checked as one in a drawing is; the message's menu; or why one
    /// couldn't open. True when what the reader shows changed.
    pub(crate) fn refresh_web_pages(&mut self, tx: &mut Tx) -> bool {
        let shown = reader::shown(self);
        let scale = f32::from(self.text_scale.percent()) / 100.0;
        let remote: Vec<MessageId> =
            shown.iter().copied().filter(|&message| reader::loads_remote_images(self, message)).collect();
        let (changed, heard) =
            self.web_pages.refresh(&mut self.bodies, &shown, scale, |message| remote.contains(&message));
        for heard in heard {
            match heard {
                Heard::Follow { message, window, href } => reader::follow_link(self, message, window, &href, tx),
                Heard::Menu { message, picture, at } => {
                    reader::open_on_message(self, message, picture.as_ref(), at);
                }
                Heard::Failed(why) => self.tell(format!("Couldn’t show the message as its sender laid it out: {why}.")),
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests;
