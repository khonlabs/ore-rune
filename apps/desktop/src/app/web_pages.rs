//! The pages the reader shows in the system's web view ([`ore_webview`]), each in a view of its own in a
//! host the reader places where the page goes ([`WebPage`]).
//!
//! A page is made safe from its message's HTML on a worker, for the look the reader reads it in: its
//! colour scheme, and the paper and ink Ore would draw it with. Read in another, it is made again. It
//! opens once the window has taken its host in, and shows once laid out, as tall as it is. Until then,
//! and for good once no web view can show it, Ore draws it ([`state`]).
//!
//! A page's pictures come from the message's body ([`Bodies::picture_bytes`]), those on the web
//! only where they load for it; a request waits for a picture still on its way, and is answered
//! with nothing for one not to be had. The page is loaded again once its pictures on the web may.
//!
//! What the person does over a page that is Ore's to answer comes back to the window: a link they
//! follow is checked as one in Ore's drawing is, the menu is its drawing's too, and the wheel and the
//! keys do what they do over the rest of the message. A page is let go of once its message no longer
//! shows, and of a long conversation only the newest [`MOST`] are in web views at once: each takes a
//! process of its own.
//!
//! Where the system's engine can't open a page at all, as on a Windows without WebView2, the person is
//! told once and Ore draws every page until it runs again.

mod state;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use ore_core::document::{Color, ImageSource, SourceId};
use ore_core::renderer::Renderer;
use ore_core::{Body, MessageId};
use ore_feature_reader::{self as reader, WebPage, WebPagePlace};
use ore_ui::keys;
use ore_webview::{Answer, Engine, Error, KeyPress, Look, Page, PageEvent, Pictures};
use rune::{Mods, NativeView, PointerPress, Tx};

use super::App;
use super::bodies::{Bodies, PictureBytes};
use super::wake::Wake;
use super::workers::Workers;
use crate::shell;
use state::{Act, Effect, Event, Shows, State, step};

/// The most pages in web views at once.
const MOST: usize = 8;

/// The most pages made safe at once.
const PREPARED_AT_ONCE: usize = 2;

/// What opens pages: the system's browser engine, or a stand-in in tests.
pub(crate) trait Views {
    /// Whether the window has taken `host` in, so a page opens in it.
    fn is_hosted(&self, host: &NativeView) -> bool;

    /// Opens `page` in `host`, its pictures from `pictures`, telling `told` what happens in it.
    fn open(
        &mut self,
        host: &NativeView,
        page: &Page,
        pictures: Arc<dyn Pictures>,
        told: Box<dyn Fn(PageEvent)>,
    ) -> Result<Box<dyn View>, Error>;
}

/// A page open in a web view, there until dropped.
pub(crate) trait View {
    /// Draws the page's CSS pixels `scale` points each.
    fn set_scale(&self, scale: f32) -> Result<(), Error>;

    /// Loads the page again, its pictures asked for afresh.
    fn reload(&self) -> Result<(), Error>;
}

/// The system's browser engine, keeping what it needs to run in `data`; none on a system with none a
/// window of Ore's can hold.
pub(crate) fn system(data: Option<PathBuf>) -> Option<Box<dyn Views>> {
    ore_webview::SUPPORTED.then(|| Box::new(Engine::new(data)) as _)
}

impl Views for Engine {
    fn is_hosted(&self, host: &NativeView) -> bool {
        host.in_window()
    }

    fn open(
        &mut self,
        host: &NativeView,
        page: &Page,
        pictures: Arc<dyn Pictures>,
        told: Box<dyn Fn(PageEvent)>,
    ) -> Result<Box<dyn View>, Error> {
        Ok(Box::new(Self::open(self, host, page, pictures, told)?))
    }
}

impl View for ore_webview::WebPage {
    fn set_scale(&self, scale: f32) -> Result<(), Error> {
        Self::set_scale(self, scale)
    }

    fn reload(&self) -> Result<(), Error> {
        Self::reload(self)
    }
}

pub(crate) struct WebPages {
    /// What opens them; none on a system with nothing to, or once that couldn't.
    views: Option<Box<dyn Views>>,
    pages: HashMap<MessageId, Kept>,
    /// Where the reader placed each page and the look it reads it in, as it last said.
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

/// One message's page: its host, and how far it has come.
struct Kept {
    /// The body it is made from: its message read again may say otherwise.
    body: Arc<Body>,
    host: NativeView,
    /// Whether its pictures on the web load.
    loads_web: bool,
    state: State<Box<dyn View>>,
}

/// A page to make safe: the HTML of `message`'s `body` with its document's pictures, `sources`,
/// to be read in `look`.
struct Job {
    message: MessageId,
    look: Look,
    body: Arc<Body>,
    sources: Vec<ImageSource>,
}

/// A page made safe.
struct Prepared {
    message: MessageId,
    look: Look,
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

/// What comes of the pages for the app to see to.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Heard {
    /// The person did this over `message`'s page.
    Did { message: MessageId, act: Act },
    /// No page can open, for this reason.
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

impl WebPages {
    /// Pages shown in what `views` opens, waking the window through `wake` when a worker or a web
    /// view has something for it.
    pub(crate) fn new(views: Option<Box<dyn Views>>, wake: Wake) -> Self {
        let (said_out, said_in) = mpsc::channel();
        let (asked_out, asked_in) = mpsc::channel();
        Self {
            views,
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

    /// Whether a page can show in a web view here.
    pub(crate) fn can_show(&self) -> bool {
        self.views.is_some()
    }

    /// The reader placed `message`'s page at `frame` to read it in `look`. Whether it reads it in
    /// another than before.
    pub(crate) fn place(&mut self, message: MessageId, look: Look, frame: [f32; 4]) -> bool {
        self.placed.insert(message, (look, frame)).is_none_or(|(was, _)| was != look)
    }

    /// How `message`'s page shows, `covered` where something is asked over the window.
    pub(crate) fn page(&self, message: MessageId, covered: bool) -> WebPage<'_> {
        let Some(kept) = self.pages.get(&message) else { return WebPage::Drawn };
        match kept.state.shows() {
            Shows::Drawing => WebPage::Drawn,
            Shows::Loading => WebPage::Loading(&kept.host),
            Shows::Page { height } => WebPage::Shown { view: &kept.host, height, covered },
        }
    }

    /// Brings the pages of the `wanted` messages, oldest first, up to date, read at text `scale`, their
    /// pictures on the web loading where `loads_web` says, from `bodies`: takes in what workers and web
    /// views finished, makes each page placed, opens those whose host the window took in, answers the
    /// pictures asked for, and lets go of the pages no longer wanted. True when what the reader
    /// shows changed, with what came of it for the app.
    pub(crate) fn refresh(
        &mut self,
        bodies: &mut Bodies,
        wanted: &[MessageId],
        scale: f32,
        loads_web: impl Fn(MessageId) -> bool,
    ) -> (bool, Vec<Heard>) {
        let mut changed = false;
        let mut heard = Vec::new();
        self.placed.retain(|message, _| wanted.contains(message));
        let wanted = &wanted[wanted.len().saturating_sub(MOST)..];
        self.pages.retain(|message, _| wanted.contains(message));
        self.preparer.drop_waiting(|job| !wanted.contains(&job.message));
        for &message in wanted {
            let Some(&(look, _)) = self.placed.get(&message).filter(|_| self.can_show()) else { continue };
            changed |= self.want(bodies, message, look, scale, loads_web(message), &mut heard);
        }
        let prepared: Vec<Prepared> = self.preparer.finished().collect();
        for Prepared { message, look, body, page, sources } in prepared {
            if self.is_made_from(message, &body) {
                bodies.name_pictures(message, &sources);
                changed |= self.step(bodies, message, Event::Prepared { look, page, sources }, &mut heard);
            }
        }
        changed |= self.open(bodies, scale, &mut heard);
        while let Ok(Said { message, number, event }) = self.said_in.try_recv() {
            changed |= self.step(bodies, message, Event::Said { number, event }, &mut heard);
        }
        self.answer(bodies);
        (changed, heard)
    }

    /// The reader shows `message`'s page in `look` at `scale`, its pictures on the web loading where
    /// `loads_web`: made, or made again, as that asks. True when what it shows changed.
    fn want(
        &mut self,
        bodies: &Bodies,
        message: MessageId,
        look: Look,
        scale: f32,
        loads_web: bool,
        heard: &mut Vec<Heard>,
    ) -> bool {
        let Some((body, _)) = bodies.page(message) else { return false };
        if !self.is_made_from(message, body) {
            let (state, effects) = State::new(look);
            let host = NativeView::new();
            self.pages.insert(message, Kept { body: body.clone(), host, loads_web, state });
            return self.apply(bodies, message, effects, heard);
        }
        let mut changed = self.step(bodies, message, Event::Wanted(look), heard);
        changed |= self.step(bodies, message, Event::Scaled(scale), heard);
        let loaded = self.pages.get_mut(&message).map(|kept| std::mem::replace(&mut kept.loads_web, loads_web));
        if loads_web && loaded == Some(false) {
            changed |= self.step(bodies, message, Event::WebLoads, heard);
        }
        changed
    }

    /// Whether `message`'s page is there, made from `body`.
    fn is_made_from(&self, message: MessageId, body: &Arc<Body>) -> bool {
        self.pages.get(&message).is_some_and(|kept| Arc::ptr_eq(&kept.body, body))
    }

    /// Opens each page ready whose host the window took in, at `scale`. Where one can't, none can: they
    /// are all let go of, and none opens again. True when what the reader shows changed.
    fn open(&mut self, bodies: &Bodies, scale: f32, heard: &mut Vec<Heard>) -> bool {
        let Some(views) = &mut self.views else { return false };
        let mut opened = Vec::new();
        for (&message, kept) in &self.pages {
            let Some(page) = kept.state.page_to_open().filter(|_| views.is_hosted(&kept.host)) else { continue };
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
            match views.open(&kept.host, page, pictures, Box::new(told)) {
                Ok(view) => opened.push((message, Event::Opened { number, view, scale })),
                Err(why) => {
                    self.views = None;
                    self.pages.clear();
                    heard.push(Heard::Failed(why));
                    return true;
                }
            }
        }
        let mut changed = false;
        for (message, event) in opened {
            changed |= self.step(bodies, message, event, heard);
        }
        changed
    }

    /// Moves `message`'s page on by `event`, and does what that asks. True when what the reader
    /// shows changed.
    fn step(
        &mut self,
        bodies: &Bodies,
        message: MessageId,
        event: Event<Box<dyn View>>,
        heard: &mut Vec<Heard>,
    ) -> bool {
        let Some(kept) = self.pages.get_mut(&message) else { return false };
        let effects = step(&mut kept.state, event);
        self.apply(bodies, message, effects, heard)
    }

    /// Does what a step of `message`'s page asked. True when what the reader shows changed.
    fn apply(&mut self, bodies: &Bodies, message: MessageId, effects: Vec<Effect>, heard: &mut Vec<Heard>) -> bool {
        let mut changed = false;
        for effect in effects {
            let done = match effect {
                Effect::Prepare(look) => self.prepare(bodies, message, look),
                Effect::Scale(scale) => self.on_view(message, |view| view.set_scale(scale)),
                Effect::Reload => self.on_view(message, |view| view.reload()),
                Effect::PassWheel(passes) => {
                    if let Some(kept) = self.pages.get(&message) {
                        kept.host.set_passes_scroll(passes);
                    }
                    true
                }
                Effect::Redraw => {
                    changed = true;
                    true
                }
                Effect::Do(act) => {
                    heard.push(Heard::Did { message, act });
                    true
                }
            };
            if !done {
                changed |= self.step(bodies, message, Event::Failed, heard);
            }
        }
        changed
    }

    /// Has a worker make `message`'s page safe for `look`. False with none to.
    fn prepare(&mut self, bodies: &Bodies, message: MessageId, look: Look) -> bool {
        bodies.page(message).is_some_and(|(body, document)| {
            let sources = document.sources().to_vec();
            self.preparer.ask(Job { message, look, body: body.clone(), sources }).is_ok()
        })
    }

    /// Has the web view showing `message`'s page do `what`. False where it failed.
    fn on_view(&self, message: MessageId, what: impl FnOnce(&dyn View) -> Result<(), Error>) -> bool {
        let opened = self.pages.get(&message).and_then(|kept| kept.state.opened());
        opened.is_none_or(|opened| what(opened.view.as_ref()).is_ok())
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
    fn picture<'b>(&'b self, bodies: &'b Bodies, asked: &Asked) -> PictureBytes<'b> {
        let Some(kept) = self.pages.get(&asked.message) else { return PictureBytes::Missing };
        let opened = kept.state.opened().filter(|opened| opened.number == asked.number);
        match opened.and_then(|opened| opened.sources.get(asked.id.index())) {
            Some(ImageSource::Remote(_)) if !kept.loads_web => PictureBytes::Missing,
            Some(source) => bodies.picture_bytes(asked.message, asked.id, source),
            None => PictureBytes::Missing,
        }
    }

    /// Where the point `x`, `y` from the top left of `message`'s page is in the window.
    fn in_window(&self, message: MessageId, x: f32, y: f32) -> PointerPress {
        let [left, top, ..] = self.placed.get(&message).map_or([0.0; 4], |(_, frame)| *frame);
        PointerPress { x: left + x, y: top + y }
    }
}

/// `job`'s page made safe, as its worker makes it.
fn prepare(job: Job) -> Prepared {
    let Job { message, look, body, sources } = job;
    let html = body.html.as_deref().unwrap_or_default();
    let original = ore_mime::document::original(html, look.scheme, &sources, ore_webview::picture_address);
    let page = Page::new(&original, &look);
    Prepared { message, look, body, page, sources: original.sources }
}

impl App {
    /// What shows the mail its senders designed: what the person chose, where a web view can.
    pub(crate) fn renderer(&self) -> Renderer {
        if self.web_pages.can_show() { self.choices.renderer } else { Renderer::Ore }
    }

    /// How `message`'s page shows in the system's web view.
    pub(crate) fn web_page(&self, message: MessageId) -> WebPage<'_> {
        self.web_pages.page(message, shell::asking(self))
    }

    /// The reader placed `message`'s page to show in the system's web view, as `place` says. Whether
    /// it reads it otherwise than before.
    pub(crate) fn place_web_page(&mut self, message: MessageId, place: WebPagePlace) -> bool {
        let WebPagePlace { scheme, paper, ink, frame } = place;
        let [paper, ink] = [paper, ink].map(|[r, g, b, a]| Color { r, g, b, a });
        self.web_pages.place(message, Look { scheme, paper, ink }, frame)
    }

    /// Brings the pages the reader shows in web views up to date, and sees to what the person did over
    /// them. True when what the window shows changed.
    pub(crate) fn refresh_web_pages(&mut self, tx: &mut Tx) -> bool {
        let wanted = reader::web_pages(self);
        let scale = self.text_scale.length(1.0);
        let from_web: Vec<MessageId> =
            wanted.iter().copied().filter(|&message| reader::loads_remote_images(self, message)).collect();
        let (mut changed, heard) =
            self.web_pages.refresh(&mut self.bodies, &wanted, scale, |message| from_web.contains(&message));
        for heard in heard {
            changed |= match heard {
                Heard::Did { message, act } => self.act_on_page(message, act, tx),
                Heard::Failed(why) => {
                    self.tell(format!("Ore shows your mail itself for now, as {why}."));
                    true
                }
            };
        }
        changed
    }

    /// Sees to `act`, the person's over `message`'s page. True when what the window shows changed.
    fn act_on_page(&mut self, message: MessageId, act: Act, tx: &mut Tx) -> bool {
        match act {
            Act::Follow(href) => {
                reader::follow_link(self, message, &href, tx);
                true
            }
            Act::Menu { x, y, picture } => {
                let at = self.web_pages.in_window(message, x, y);
                reader::open_on_message(self, message, picture.as_ref(), at);
                true
            }
            Act::Wheel { by, notched } => {
                reader::turn_wheel(self, by, notched, tx);
                false
            }
            // The keyboard comes back to the window with either, for the keys after.
            Act::Press(press) => {
                tx.blur();
                key_event(&press).is_some_and(|event| shell::on_key(self, &event, tx))
            }
            Act::Release => {
                tx.blur();
                false
            }
        }
    }
}

/// `press`, a key pressed over a page, as the window hears one.
fn key_event(press: &KeyPress) -> Option<rune::KeyEvent> {
    let KeyPress { key, code, shift, ctrl, alt } = press;
    // Off a Mac, where ⌘ is the menu bar's, Ctrl is what makes a key a command.
    let mods = Mods { shift: *shift, cmd: *ctrl && !cfg!(target_os = "macos"), alt: *alt, ctrl: *ctrl, logo: false };
    keys::from_browser(key, code, mods)
}

#[cfg(test)]
mod tests;
