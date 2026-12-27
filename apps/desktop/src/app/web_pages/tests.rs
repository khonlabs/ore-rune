use std::cell::{RefCell, RefMut};
use std::rc::Rc;
use std::time::Duration;

use ore_calendar::store::CalendarChanges;
use ore_core::document::{Color, ColorScheme, Href};
use ore_core::{InlineImage, MailStore, MailboxRole, Scope, fixture};
use ore_feature_settings::Choice;
use ore_webview::Served;
use rune::{Key, KeyPlatform, Runtime};

use super::*;
use crate::app::disk::{Disk, Done, Source};
use crate::app::fake_web::FakeWeb;
use crate::testing;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n-the-logo";
const GIF: &[u8] = b"GIF89a-the-hero";
const HERO: &str = "https://cdn.example/hero.png";
const DOT: &str = "https://cdn.example/dot.png";

const LIGHT: Look = Look { scheme: ColorScheme::Light, paper: Color::WHITE, ink: Color::BLACK };
const FRAME: [f32; 4] = [300.0, 120.0, 800.0, 600.0];

/// A page the stand-in opened: its document, where its pictures are asked for, and what it says.
struct Opening {
    html: String,
    pictures: Arc<dyn Pictures>,
    told: Box<dyn Fn(PageEvent)>,
    /// Each scale it was drawn at.
    scales: Vec<f32>,
    /// How many times it was loaded again.
    reloads: usize,
    /// Whether it is still open.
    is_open: bool,
}

/// What the stand-in did, and what it does.
#[derive(Default)]
struct Log {
    /// Whether the window has taken hosts in.
    hosted: bool,
    /// Why a page doesn't open, if it doesn't.
    fails: Option<Error>,
    opened: Vec<Opening>,
}

/// An engine that shows nothing, but opens pages where the system's would.
#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Log>>);

/// The page it opened at `number`.
struct FakeView {
    log: Rc<RefCell<Log>>,
    number: usize,
}

impl Views for Fake {
    fn is_hosted(&self, _: &NativeView) -> bool {
        self.0.borrow().hosted
    }

    fn open(
        &mut self,
        _: &NativeView,
        page: &Page,
        pictures: Arc<dyn Pictures>,
        told: Box<dyn Fn(PageEvent)>,
    ) -> Result<Box<dyn View>, Error> {
        let mut log = self.0.borrow_mut();
        if let Some(why) = log.fails.clone() {
            return Err(why);
        }
        let html = page.html().to_owned();
        log.opened.push(Opening { html, pictures, told, scales: Vec::new(), reloads: 0, is_open: true });
        Ok(Box::new(FakeView { log: self.0.clone(), number: log.opened.len() - 1 }))
    }
}

impl View for FakeView {
    fn set_scale(&self, scale: f32) -> Result<(), Error> {
        self.log.borrow_mut().opened[self.number].scales.push(scale);
        Ok(())
    }

    fn reload(&self) -> Result<(), Error> {
        self.log.borrow_mut().opened[self.number].reloads += 1;
        Ok(())
    }
}

impl Drop for FakeView {
    fn drop(&mut self) {
        self.log.borrow_mut().opened[self.number].is_open = false;
    }
}

/// Bodies and their pages over the demo store, saved to a disk in memory, waking a channel the
/// test waits on.
struct Setup {
    bodies: Bodies,
    pages: WebPages,
    engine: Fake,
    disk: Disk,
    store: MailStore,
    woken: Receiver<()>,
    /// Whether pictures on the web load.
    loads_web: bool,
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
    let engine = Fake::default();
    let pages = WebPages::new(Some(Box::new(engine.clone())), wake);
    Setup { bodies, pages, engine, disk, store, woken, loads_web: false }
}

/// A designed page: a logo the message carries, a hero on the web, a cursor only a web view loads, and a
/// link.
fn designed() -> Body {
    let html = format!(
        r##"<table width="600" bgcolor="#eeeeee"><tr><td><img src="cid:logo" alt="Shop"><img src="{HERO}" alt="Sale">
        <ul style="list-style-image: url({DOT})"><li>Half off</li></ul>
        <a href="https://shop.example/sale">See the sale</a></td></tr></table>"##
    );
    Body {
        plain: "Shop Sale Half off See the sale".to_owned(),
        html: Some(html),
        images: vec![InlineImage {
            content_id: "logo".to_owned(),
            mime_type: "image/png".to_owned(),
            data: PNG.into(),
        }],
        ..Body::default()
    }
}

impl Setup {
    /// The `n`th newest message, its body now `body`.
    fn give(&mut self, n: usize, body: Body) -> MessageId {
        let message = self.store.messages_in(Scope::AllMail)[n];
        self.store.set_body(message, body).unwrap();
        self.disk.save(self.store.take_changes(), CalendarChanges::default());
        message
    }

    fn log(&self) -> RefMut<'_, Log> {
        self.engine.0.borrow_mut()
    }

    /// What the window does each frame: takes in the bodies the disk read, refreshes them, then
    /// the pages of those `shown`.
    fn refresh(&mut self, shown: &[MessageId]) -> (bool, Vec<Heard>) {
        for done in self.disk.finished() {
            if let Done::Body(message, body) = done {
                self.bodies.arrived(message, body.unwrap());
            }
        }
        let loads_web = self.loads_web;
        self.bodies.refresh(&mut self.disk, shown, &[], |_| None, |_| loads_web, Renderer::WebView);
        self.pages.refresh(&mut self.bodies, shown, 1.0, |_| loads_web)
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
        match self.pages.page(message, false) {
            WebPage::Drawn => "drawn".to_owned(),
            WebPage::Loading(_) => "loading".to_owned(),
            WebPage::Shown { height, .. } => format!("shown {height}"),
        }
    }

    /// `designed` open in a web view, laid out 900 points tall.
    fn shown(web: FakeWeb) -> (Self, MessageId) {
        let mut s = setup(web);
        let message = s.give(0, designed());
        s.pages.place(message, LIGHT, FRAME);
        s.log().hosted = true;
        s.until(&[message], |s| s.log().opened.len() == 1);
        s.say(message, 0, PageEvent::Laid { height: 900.0, spills: false });
        (s, message)
    }

    /// Picture `id` as the `index`th web view asks for it, once the window has looked again.
    fn ask(&mut self, message: MessageId, index: usize, id: u32) -> Receiver<Served> {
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
fn answered(served: &Receiver<Served>) -> Served {
    served.recv_timeout(Duration::from_secs(10)).expect("an answer")
}

#[test]
fn a_page_placed_is_made_safe_then_opens_once_its_host_is_in_the_window() {
    let mut s = setup(FakeWeb::default());
    let message = s.give(0, designed());
    s.until(&[message], |s| s.bodies.page(message).is_some());
    assert_eq!(s.shows(message), "drawn", "not placed yet");
    s.pages.place(message, LIGHT, FRAME);
    s.until(&[message], |s| s.shows(message) == "loading");
    s.refresh(&[message]);
    assert!(s.log().opened.is_empty(), "not before the window takes its host in");

    s.log().hosted = true;
    s.refresh(&[message]);
    let html = s.log().opened[0].html.clone();
    assert!(html.starts_with("<!DOCTYPE html>"), "{html}");
    assert!(html.contains("color-scheme: light !important") && html.contains("See the sale"), "{html}");
    assert!(!html.contains(HERO) && !html.contains("cid:"), "its pictures at Ore's addresses: {html}");
    assert_eq!(s.log().opened[0].scales, [1.0], "at the person's scale");
    assert_eq!(s.shows(message), "loading", "drawn until laid out");

    let (changed, heard) = s.say(message, 0, PageEvent::Laid { height: 900.0, spills: false });
    assert!(changed && heard.is_empty());
    assert_eq!(s.shows(message), "shown 900");
}

#[test]
fn a_page_read_otherwise_opens_anew_and_the_one_before_is_let_go_of() {
    let (mut s, message) = Setup::shown(FakeWeb::default());
    assert!(!s.pages.place(message, LIGHT, [0.0; 4]), "only moved");
    let dark = Look { scheme: ColorScheme::Dark, ..LIGHT };
    assert!(s.pages.place(message, dark, FRAME));
    s.until(&[message], |s| s.log().opened.len() == 2);
    assert!(!s.log().opened[0].is_open);
    assert_eq!(s.shows(message), "loading");

    // Its message says otherwise now, read again.
    let body = Body { html: Some(r#"<p bgcolor="red">Sold out</p>"#.to_owned()), ..Body::default() };
    assert!(s.bodies.downloaded(message, Ok(body)));
    s.until(&[message], |s| s.log().opened.len() == 3);
    assert!(s.log().opened[2].html.contains("Sold out"));
}

#[test]
fn a_pages_pictures_come_from_its_message_and_from_the_web_only_where_that_loads() {
    let (mut s, message) = Setup::shown(FakeWeb::with(HERO, GIF));
    let [logo, hero, dot] = [0, 1, 2].map(|id| s.ask(message, 0, id));
    assert_eq!(answered(&logo), Served::Picture { mime_type: "image/png", bytes: PNG.to_vec() });
    assert_eq!(answered(&hero), Served::Missing, "the web waits for the person");
    assert_eq!(answered(&dot), Served::Missing);
    assert_eq!(answered(&s.ask(message, 0, 9)), Served::Missing, "the page names no such picture");

    s.loads_web = true;
    s.refresh(&[message]);
    assert_eq!(s.log().opened[0].reloads, 1, "the page asks for them again");
    s.refresh(&[message]);
    assert_eq!(s.log().opened.iter().map(|opening| opening.reloads).collect::<Vec<_>>(), [1], "once, in the same view");
    let [hero, dot] = [1, 2].map(|id| s.ask(message, 0, id));
    s.until(&[message], |s| s.bodies.is_settled() && s.pages.waiting.is_empty());
    assert_eq!(answered(&hero), Served::Picture { mime_type: "image/gif", bytes: GIF.to_vec() });
    assert_eq!(answered(&dot), Served::Missing, "the web had none there");
}

#[test]
fn a_menu_opens_where_it_was_asked_for_in_the_window() {
    let (mut s, message) = Setup::shown(FakeWeb::default());
    let (_, heard) = s.say(message, 0, PageEvent::Menu { x: 40.0, y: 10.0, picture: Some(SourceId(0)) });
    let picture = Some(ImageSource::Attached("logo".to_owned()));
    assert_eq!(heard, [Heard::Did { message, act: Act::Menu { x: 40.0, y: 10.0, picture } }]);
    assert_eq!(s.pages.in_window(message, 40.0, 10.0), PointerPress { x: 340.0, y: 130.0 });
}

#[test]
fn where_no_page_can_open_ore_draws_them_all_and_says_why_once() {
    let mut s = setup(FakeWeb::default());
    let message = s.give(0, designed());
    s.pages.place(message, LIGHT, FRAME);
    s.until(&[message], |s| s.shows(message) == "loading");
    let why = Error::Failed("no runtime".to_owned());
    s.log().fails = Some(why.clone());
    s.log().hosted = true;
    assert_eq!(s.refresh(&[message]), (true, vec![Heard::Failed(why)]));
    assert_eq!(s.shows(message), "drawn");
    assert!(!s.pages.can_show());
    assert_eq!(s.refresh(&[message]), (false, Vec::new()));
}

#[test]
fn a_page_is_let_go_of_once_its_message_no_longer_shows() {
    let (mut s, message) = Setup::shown(FakeWeb::default());
    s.refresh(&[]);
    assert_eq!(s.shows(message), "drawn");
    assert!(s.pages.pages.is_empty() && s.pages.placed.is_empty() && !s.log().opened[0].is_open);
    assert_eq!(answered(&s.ask(message, 0, 0)), Served::Missing);
}

#[test]
fn only_the_newest_of_a_long_conversation_are_in_web_views() {
    let mut s = setup(FakeWeb::default());
    let messages: Vec<MessageId> = (0..=MOST).map(|n| s.give(n, designed())).collect();
    for &message in &messages {
        s.pages.place(message, LIGHT, FRAME);
    }
    s.log().hosted = true;
    s.until(&messages, |s| s.log().opened.len() == MOST);
    s.refresh(&messages);
    assert_eq!(s.shows(messages[0]), "drawn");
    assert!(messages[1..].iter().all(|&message| s.shows(message) == "loading"));
}

#[test]
fn a_message_without_html_has_no_page() {
    let mut s = setup(FakeWeb::default());
    let message = s.give(0, Body::text("Lunch on Friday?"));
    s.pages.place(message, LIGHT, FRAME);
    s.until(&[message], |s| s.bodies.reading(message).document().is_some());
    s.refresh(&[message]);
    assert!(s.pages.pages.is_empty());
}

/// Ore on the demo with `designed` open in a web view of `engine`'s, the person having chosen those.
fn window(engine: &Fake) -> (Runtime<App>, Receiver<()>, MessageId) {
    let mut app = testing::demo();
    app.web_pages = WebPages::new(Some(Box::new(engine.clone())), app.wake.clone());
    app.make_choice(Choice::Renderer(Renderer::WebView));
    let message = app.store.messages_in(Scope::AllInboxes)[0];
    app.store.set_body(message, designed()).unwrap();
    engine.0.borrow_mut().hosted = true;
    let (mut rt, woken) = testing::window(app);
    rt.click(&format!("message-{}", message.0));
    testing::settle(&mut rt, &woken);
    for _ in 0..200 {
        if !engine.0.borrow().opened.is_empty() {
            break;
        }
        woken.recv_timeout(Duration::from_millis(50)).unwrap_or(());
        testing::settle(&mut rt, &woken);
    }
    tell(&mut rt, engine, PageEvent::Laid { height: 2400.0, spills: false });
    (rt, woken, message)
}

/// Has `event` heard from the page `engine` opened last, and the window look again.
fn tell(rt: &mut Runtime<App>, engine: &Fake, event: PageEvent) {
    (engine.0.borrow().opened.last().expect("a page opened").told)(event);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

fn key(key: &str, code: &str, ctrl: bool) -> PageEvent {
    PageEvent::Key(KeyPress { key: key.to_owned(), code: code.to_owned(), shift: false, ctrl, alt: false })
}

#[test]
fn the_reader_shows_a_page_in_its_web_view_and_the_window_answers_what_is_done_over_it() {
    let engine = Fake::default();
    let (mut rt, _woken, message) = window(&engine);
    let views = rt.native_views();
    assert_eq!((views.len(), views[0].rect[3] / rt.env().scale), (1, 2400.0), "as tall as it is");

    let href = Href::parse("https://shop.example/sale").expect("a link");
    tell(&mut rt, &engine, PageEvent::Menu { x: 40.0, y: 10.0, picture: None });
    assert_eq!(rt.state.reader.menu_messages(), [message], "the message's own menu");
    rt.update(|app, _| app.reader.stop_asking());

    // One the message says goes elsewhere is shown to the person first.
    let elsewhere = Href::parse("https://elsewhere.example/").expect("a link");
    tell(&mut rt, &engine, PageEvent::Link(elsewhere));
    tell(&mut rt, &engine, PageEvent::Link(href));

    // e on a Thai keyboard archives the message, as it does with the window's keyboard.
    assert!(rt.state.store.message(message).is_some_and(|m| rt.state.store.lies_in(m, MailboxRole::Inbox)));
    tell(&mut rt, &engine, key("ำ", "KeyE", false));
    assert!(rt.state.selection.open() != Some(message), "archived, the next one opens");
    assert!(!engine.0.borrow().opened[0].is_open, "and its page is let go of");
}

#[test]
fn what_is_chosen_applies_to_the_message_open() {
    let engine = Fake::default();
    let (mut rt, woken, message) = window(&engine);
    rt.update(|app, _| app.make_choice(Choice::Renderer(Renderer::Ore)));
    testing::settle(&mut rt, &woken);
    assert!(rt.native_views().is_empty() && !engine.0.borrow().opened[0].is_open);
    let body = format!("reader-body-{}", message.0);
    assert!(rt.elements().iter().any(|element| element.key.as_deref() == Some(&body)), "Ore draws it");
}

#[test]
fn a_key_with_ctrl_is_a_command_only_where_ctrl_makes_one() {
    let PageEvent::Key(press) = key("n", "KeyN", true) else { unreachable!() };
    let on_mac = KeyPlatform::current() == KeyPlatform::Mac;
    let expected = if on_mac { Key::Text("n".to_owned()) } else { Key::Command('n') };
    assert_eq!(key_event(&press).map(|event| event.key.clone()), Some(expected));
}
