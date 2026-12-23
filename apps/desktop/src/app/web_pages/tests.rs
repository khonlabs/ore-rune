use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use ore_calendar::store::CalendarChanges;
use ore_core::document::Color;
use ore_core::{Body, InlineImage, MailStore, Scope, fixture};
use ore_webview::Served;

use super::*;
use crate::app::disk::{Disk, Done, Source};
use crate::app::fake_web::FakeWeb;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n-the-logo";
const GIF: &[u8] = b"GIF89a-the-hero";
const HERO: &str = "https://cdn.example/hero.png";
const DOT: &str = "https://cdn.example/dot.png";

const LIGHT: Look = Look { scheme: ColorScheme::Light, paper: Color::WHITE, ink: Color::BLACK, text_size: 14.0 };
const FRAME: [f32; 4] = [300.0, 120.0, 800.0, 600.0];

/// A page the stand-in opened: its document, where its pictures are asked for, and what it says.
struct Opening {
    html: String,
    pictures: Arc<dyn Pictures>,
    told: Box<dyn Fn(PageEvent)>,
}

/// What the stand-in did, and what it does.
#[derive(Default)]
struct Log {
    /// Whether the window has taken hosts in.
    hosted: bool,
    /// Why a page doesn't open, if it doesn't.
    fails: Option<Error>,
    opened: Vec<Opening>,
    /// Each zoom laid out, by the web view's place in `opened`.
    zooms: Vec<(usize, f32)>,
}

/// A web view that shows nothing, but opens where the system's would.
#[derive(Default)]
struct Fake(Rc<RefCell<Log>>);

impl Views for Fake {
    type View = usize;

    fn is_hosted(&self, _: &NativeView) -> bool {
        self.0.borrow().hosted
    }

    fn open(
        &self,
        _: &NativeView,
        page: &Page,
        pictures: Arc<dyn Pictures>,
        told: impl Fn(PageEvent) + 'static,
    ) -> Result<usize, Error> {
        let mut log = self.0.borrow_mut();
        if let Some(why) = log.fails.clone() {
            return Err(why);
        }
        log.opened.push(Opening { html: page.html().to_owned(), pictures, told: Box::new(told) });
        Ok(log.opened.len() - 1)
    }

    fn zoom(&self, view: &usize, zoom: f32) -> Result<(), Error> {
        self.0.borrow_mut().zooms.push((*view, zoom));
        Ok(())
    }
}

/// Bodies and their pages over the demo store, saved to a disk in memory, waking a channel the
/// test waits on.
struct Setup {
    bodies: Bodies,
    pages: WebPages<Fake>,
    disk: Disk,
    store: MailStore,
    woken: mpsc::Receiver<()>,
    /// Whether pictures on the web load.
    remote: bool,
}

fn setup(web: FakeWeb) -> Setup {
    let wake = Wake::default();
    let (woke, woken) = mpsc::channel();
    // Once a test is over, nobody listens.
    wake.set(Arc::new(move || woke.send(()).unwrap_or(())));
    let mut disk = Disk::start(Source::Memory, wake.clone());
    let mut store = fixture::demo();
    disk.save(store.take_changes(), CalendarChanges::default());
    let bodies = Bodies::new(Arc::new(web), wake.clone());
    Setup { bodies, pages: WebPages::new(wake), disk, store, woken, remote: false }
}

/// A designed page: a logo the message carries, a hero on the web, a list whose dots only its
/// web page draws, and a link.
fn designed() -> Body {
    let html = format!(
        r#"<table width="600"><tr><td><img src="cid:logo" alt="Shop"><img src="{HERO}" alt="Sale">
        <ul style="list-style-image: url({DOT})"><li>Half off</li></ul>
        <a href="https://shop.example/sale">See the sale</a></td></tr></table>"#
    );
    Body {
        text: None,
        plain: "Shop Sale Half off See the sale".to_owned(),
        html: Some(html),
        images: vec![InlineImage {
            content_id: "logo".to_owned(),
            mime_type: "image/png".to_owned(),
            data: PNG.into(),
        }],
        unsubscribe: None,
    }
}

impl Setup {
    /// The newest inbox message, its body now `body`.
    fn open(&mut self, body: Body) -> MessageId {
        let message = self.store.messages_in(Scope::AllInboxes)[0];
        self.store.set_body(message, body).unwrap();
        self.disk.save(self.store.take_changes(), CalendarChanges::default());
        message
    }

    fn log(&self) -> std::cell::RefMut<'_, Log> {
        self.pages.views.0.borrow_mut()
    }

    /// What the window does each frame: takes in the bodies the disk read, refreshes them, then
    /// the pages of those `shown`.
    fn refresh(&mut self, shown: &[MessageId]) -> (bool, Vec<Heard>) {
        let finished: Vec<Done> = self.disk.finished().collect();
        for done in finished {
            if let Done::Body(message, body) = done {
                self.bodies.arrived(message, body.unwrap());
            }
        }
        let remote = self.remote;
        self.bodies.refresh(&mut self.disk, shown, &[], |_| None, |_| remote);
        self.pages.refresh(&mut self.bodies, shown, 1.0, |_| remote)
    }

    /// Refreshes until `done`, as the window does each time it's woken.
    fn until(&mut self, shown: &[MessageId], done: impl Fn(&Self) -> bool) {
        loop {
            self.refresh(shown);
            if done(self) {
                return;
            }
            self.woken.recv_timeout(Duration::from_secs(10)).expect("finished work wakes the window");
        }
    }

    fn shows(&self, message: MessageId) -> String {
        match self.pages.original(message) {
            OriginalView::Drawn => "drawn".to_owned(),
            OriginalView::Loading(_) => "loading".to_owned(),
            OriginalView::Shown { height, .. } => format!("shown {height}"),
        }
    }

    /// Opens `message`'s page placed and in the window, as the `number`th web view.
    fn opened(&mut self, message: MessageId, number: usize) {
        self.log().hosted = true;
        self.until(&[message], |s| s.log().opened.len() == number);
    }

    /// Picture `id` as the `index`th web view asks for it, once the window has looked again.
    fn ask(&mut self, message: MessageId, index: usize, id: u32) -> mpsc::Receiver<Served> {
        let (sent, served) = mpsc::channel();
        let pictures = self.log().opened[index].pictures.clone();
        pictures.picture(SourceId(id), Answer::new(move |answer| sent.send(answer).unwrap_or(())));
        self.refresh(&[message]);
        served
    }

    /// Says `event` from the `index`th web view, and what the window then hears.
    fn say(&mut self, message: MessageId, index: usize, event: PageEvent) -> (bool, Vec<Heard>) {
        (self.log().opened[index].told)(event);
        self.refresh(&[message])
    }
}

/// Waits for the answer `served` gets.
fn answered(served: &mpsc::Receiver<Served>) -> Served {
    served.recv_timeout(Duration::from_secs(10)).expect("an answer")
}

#[test]
fn a_page_placed_is_made_safe_then_opens_once_its_host_is_in_the_window() {
    let mut s = setup(FakeWeb::default());
    let message = s.open(designed());
    s.pages.place(message, LIGHT, FRAME);
    s.until(&[message], |s| s.shows(message) == "loading");
    s.refresh(&[message]);
    assert!(s.log().opened.is_empty(), "not before the window takes its host in");

    s.opened(message, 1);
    let html = s.log().opened[0].html.clone();
    assert!(html.starts_with("<!DOCTYPE html>"), "{html}");
    assert!(html.contains("color-scheme: light !important") && html.contains("See the sale"), "{html}");
    assert!(!html.contains(HERO) && !html.contains("cid:"), "its pictures at Ore's addresses: {html}");
    assert_eq!(s.log().zooms, [(0, 1.0)], "at the person's scale");
    assert_eq!(s.shows(message), "loading", "drawn until laid out");

    let (changed, heard) = s.say(message, 0, PageEvent::Measured { needed_width: 600.0, height: 900.0 });
    assert!(changed && heard.is_empty());
    assert_eq!(s.shows(message), "shown 900");
}

#[test]
fn a_page_fits_a_narrow_pane_and_follows_the_persons_text_scale() {
    let mut s = setup(FakeWeb::default());
    let message = s.open(designed());
    s.pages.place(message, LIGHT, [0.0, 0.0, 450.0, 600.0]);
    s.opened(message, 1);
    s.say(message, 0, PageEvent::Measured { needed_width: 600.0, height: 1000.0 });
    assert_eq!(s.shows(message), "shown 750");
    assert_eq!(s.log().zooms.last(), Some(&(0, 0.75)));
    let (changed, _) = s.pages.refresh(&mut s.bodies, &[message], 1.25, |_| false);
    assert!(changed);
    assert_eq!(s.log().zooms.last(), Some(&(0, 0.9375)), "75% of the larger scale");
    assert_eq!(s.shows(message), "shown 937.5");
}

#[test]
fn a_pages_pictures_come_from_its_message_and_from_the_web_only_where_that_loads() {
    let mut s = setup(FakeWeb::with(HERO, GIF));
    let message = s.open(designed());
    s.pages.place(message, LIGHT, FRAME);
    s.opened(message, 1);
    let (logo, hero, dot) = (s.ask(message, 0, 0), s.ask(message, 0, 1), s.ask(message, 0, 2));
    assert_eq!(answered(&logo), Served::Picture { mime_type: "image/png", bytes: PNG.to_vec() });
    assert_eq!(answered(&hero), Served::Missing, "the web waits for the person");
    assert_eq!(answered(&dot), Served::Missing);
    assert_eq!(answered(&s.ask(message, 0, 9)), Served::Missing, "the page names no such picture");

    // Loading pictures from the web makes the page again, opened anew.
    s.remote = true;
    s.until(&[message], |s| s.shows(message) == "loading" && s.log().opened.len() == 2);
    let (hero, dot) = (s.ask(message, 1, 1), s.ask(message, 1, 2));
    s.until(&[message], |s| s.bodies.is_settled());
    assert_eq!(answered(&hero), Served::Picture { mime_type: "image/gif", bytes: GIF.to_vec() });
    assert_eq!(answered(&dot), Served::Missing, "the web had none there");
    assert_eq!(answered(&s.ask(message, 0, 0)), Served::Missing, "a web view let go of gets nothing");
}

#[test]
fn a_link_followed_is_checked_by_the_reader_and_a_menu_is_the_messages() {
    let mut s = setup(FakeWeb::default());
    let message = s.open(designed());
    s.pages.place(message, LIGHT, FRAME);
    s.opened(message, 1);
    let href = Href::parse("https://shop.example/sale").expect("a link");
    let (_, heard) = s.say(message, 0, PageEvent::Link(href.clone()));
    assert_eq!(heard, [Heard::Follow { message, window: ColorScheme::Light, href }]);
    // Over its logo, which the message carries, and beside its pictures.
    for (id, picture) in [(Some(SourceId(0)), Some(ImageSource::Attached("logo".to_owned()))), (None, None)] {
        let menu = PageEvent::Menu { x: 40.0, y: 10.0, link: None, picture: id, selection: String::new() };
        let (_, heard) = s.say(message, 0, menu);
        assert_eq!(heard, [Heard::Menu { message, picture, at: PointerPress { x: 340.0, y: 130.0 } }]);
    }
}

#[test]
fn a_page_that_cant_open_is_drawn_and_says_why() {
    let mut s = setup(FakeWeb::default());
    let message = s.open(designed());
    s.pages.place(message, LIGHT, FRAME);
    s.until(&[message], |s| s.shows(message) == "loading");
    let why = Error::Failed("no runtime".to_owned());
    s.log().fails = Some(why.clone());
    s.log().hosted = true;
    let (changed, heard) = s.refresh(&[message]);
    assert!(changed);
    assert_eq!(heard, [Heard::Failed(why)]);
    assert_eq!(s.shows(message), "drawn");
}

#[test]
fn a_page_is_let_go_of_once_its_message_no_longer_shows() {
    let mut s = setup(FakeWeb::default());
    let message = s.open(designed());
    s.pages.place(message, LIGHT, FRAME);
    s.opened(message, 1);
    s.refresh(&[]);
    assert_eq!(s.shows(message), "drawn");
    assert!(s.pages.pages.is_empty() && s.pages.placed.is_empty());
    assert_eq!(answered(&s.ask(message, 0, 0)), Served::Missing);
}

#[test]
fn a_message_without_html_has_no_page() {
    let mut s = setup(FakeWeb::default());
    let message = s.open(Body::text("Lunch on Friday?"));
    s.pages.place(message, LIGHT, FRAME);
    s.log().hosted = true;
    s.until(&[message], |s| s.bodies.reading(message).document().is_some());
    s.refresh(&[message]);
    assert_eq!(s.shows(message), "drawn");
    assert!(s.pages.pages.is_empty());
}
