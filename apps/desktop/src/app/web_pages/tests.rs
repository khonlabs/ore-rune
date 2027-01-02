use std::cell::{RefCell, RefMut};
use std::rc::Rc;
use std::time::Duration;

use ore_calendar::store::CalendarChanges;
use ore_core::document::{Color, ColorScheme, Href};
use ore_core::{InlineImage, MailStore, MailboxRole, Scope, fixture};
use ore_feature_settings::Choice;
use ore_webview::{PageEvent, Served};
use rune::{Key, KeyPlatform, Runtime};

use super::panes::View;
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

/// The page every web view is given first in these tests.
const FIRST: PageId = PageId(1);

/// Seconds enough for the window to come to rest.
const A_WHILE: f64 = 1.0;

/// A web view the stand-in opened: where its pages' pictures are asked for, whom it tells what happens in it,
/// and what was asked of it.
struct Opening {
    pictures: Arc<dyn Pictures>,
    told: Box<dyn Fn(ViewEvent)>,
    /// The pages it was given, in turn.
    shown: Vec<Page>,
    /// Each scale its pages were drawn at.
    scales: Vec<f32>,
    /// Whether it is still open.
    is_open: bool,
}

impl Opening {
    /// The page it was given last.
    fn page(&self) -> &Page {
        self.shown.last().expect("given a page")
    }
}

/// What the stand-in did, and what it does.
#[derive(Default)]
struct Log {
    /// Whether the window has taken hosts in.
    hosted: bool,
    /// Why no web view opens, if none does.
    fails: Option<Error>,
    opened: Vec<Opening>,
}

/// An engine that shows nothing, but opens web views where the system's would.
#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Log>>);

/// The web view it opened at `number`.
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
        pictures: Arc<dyn Pictures>,
        told: Box<dyn Fn(ViewEvent)>,
    ) -> Result<Box<dyn View>, Error> {
        let mut log = self.0.borrow_mut();
        if let Some(why) = log.fails.clone() {
            return Err(why);
        }
        log.opened.push(Opening { pictures, told, shown: Vec::new(), scales: Vec::new(), is_open: true });
        Ok(Box::new(FakeView { log: self.0.clone(), number: log.opened.len() - 1 }))
    }
}

impl View for FakeView {
    fn show(&self, page: &Page) -> Result<(), Error> {
        self.log.borrow_mut().opened[self.number].shown.push(page.clone());
        Ok(())
    }

    fn set_scale(&self, scale: f32) -> Result<(), Error> {
        self.log.borrow_mut().opened[self.number].scales.push(scale);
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
    /// Whether the person has web views show all their mail.
    keeps_one: bool,
    /// The window's clock.
    now: f64,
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
    Setup { bodies, pages, engine, disk, store, woken, loads_web: false, keeps_one: true, now: 0.0 }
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
        let reading = Reading { wanted: shown, scale: 1.0, keeps_one: self.keeps_one, now: self.now };
        self.pages.refresh(&mut self.bodies, &reading, |_| loads_web)
    }

    /// [`Self::refresh`] once the window has been at rest a while since the last.
    fn rest(&mut self, shown: &[MessageId]) -> (bool, Vec<Heard>) {
        self.now += A_WHILE;
        self.refresh(shown)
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
            WebPage::Loading { height: None, .. } => "loading".to_owned(),
            WebPage::Loading { height: Some(height), .. } => format!("settling {height}"),
            WebPage::Shown { height, .. } => format!("shown {height}"),
        }
    }

    /// Whether `message`'s page is made safe, in a web view or waiting for one.
    fn is_made(&self, message: MessageId) -> bool {
        let state = self.pages.pages.get(&message).map(|kept| &kept.state);
        state.is_some_and(|state| state.page_to_open().is_some() || state.opened().is_some())
    }

    /// One web view open, showing nothing yet: the window at rest with the person's mail shown in them.
    fn ready(web: FakeWeb) -> Self {
        let mut s = setup(web);
        s.log().hosted = true;
        s.refresh(&[]);
        s.rest(&[]);
        assert_eq!(s.log().opened.len(), 1);
        s
    }

    /// `designed` shown in a web view, 900 points tall.
    fn shown(web: FakeWeb) -> (Self, MessageId) {
        let mut s = Self::ready(web);
        let message = s.give(0, designed());
        s.pages.place(message, LIGHT, FRAME);
        s.until(&[message], |s| s.shows(message) == "loading");
        s.show(message, 0, 900.0);
        (s, message)
    }

    /// Has the `index`th web view lay its page out `height` tall, and draw it.
    fn show(&mut self, message: MessageId, index: usize, height: f32) {
        self.say(message, index, PageEvent::Laid { height, spills: false });
        self.say(message, index, PageEvent::Drawn);
        assert_eq!(self.shows(message), format!("shown {height}"));
    }

    /// Picture `id` of `page` as the `index`th web view asks for it, once the window has looked again.
    fn ask(&mut self, message: MessageId, index: usize, page: PageId, id: u32) -> Receiver<Served> {
        let (sent, served) = mpsc::channel();
        let pictures = self.log().opened[index].pictures.clone();
        pictures.picture(page, SourceId(id), Answer::new(move |answer| sent.send(answer).unwrap_or(())));
        self.refresh(&[message]);
        served
    }

    /// Says `event` from the page the `index`th web view shows, and what the window then hears.
    fn say(&mut self, message: MessageId, index: usize, event: PageEvent) -> (bool, Vec<Heard>) {
        let page = self.log().opened[index].page().id();
        self.tell(message, index, ViewEvent::Page(page, event))
    }

    /// Tells `event` from the `index`th web view, and what the window then hears.
    fn tell(&mut self, message: MessageId, index: usize, event: ViewEvent) -> (bool, Vec<Heard>) {
        (self.log().opened[index].told)(event);
        self.refresh(&[message])
    }
}

/// Waits for the answer `served` gets.
fn answered(served: &Receiver<Served>) -> Served {
    served.recv_timeout(Duration::from_secs(10)).expect("an answer")
}

#[test]
fn a_web_view_opens_ahead_of_the_mail_once_the_window_is_at_rest() {
    let mut s = setup(FakeWeb::default());
    let (changed, _) = s.refresh(&[]);
    assert!(changed && s.pages.next_host().is_some(), "for the window to take in");
    let due = s.pages.next_due(s.now).expect("due once at rest");
    s.now = due;
    s.refresh(&[]);
    assert!(s.log().opened.is_empty(), "not before the window takes its host in");
    assert_eq!(s.pages.next_due(s.now), None, "nor is it asked over and over");

    s.log().hosted = true;
    let (changed, _) = s.refresh(&[]);
    assert!(changed && s.pages.next_host().is_none());
    assert_eq!(s.log().opened.len(), 1);
    assert_eq!(s.rest(&[]), (false, Vec::new()));
    assert_eq!((s.log().opened.len(), s.pages.next_due(s.now)), (1, None), "one is enough");
}

#[test]
fn a_page_placed_is_made_safe_then_shows_once_drawn_as_tall_as_it_is() {
    let mut s = Setup::ready(FakeWeb::default());
    let message = s.give(0, designed());
    s.until(&[message], |s| s.bodies.page(message).is_some());
    assert_eq!(s.shows(message), "drawn", "not placed yet");
    s.pages.place(message, LIGHT, FRAME);
    s.until(&[message], |s| s.shows(message) == "loading");
    let html = s.log().opened[0].page().html().to_owned();
    assert!(html.starts_with("<!DOCTYPE html>"), "{html}");
    assert!(html.contains("color-scheme: light !important") && html.contains("See the sale"), "{html}");
    assert!(!html.contains(HERO) && !html.contains("cid:"), "its pictures at Ore's addresses: {html}");
    assert_eq!(s.log().opened[0].scales, [1.0], "at the person's scale");

    let (changed, heard) = s.say(message, 0, PageEvent::Laid { height: 900.0, spills: false });
    assert!(changed && heard.is_empty());
    assert_eq!(s.shows(message), "settling 900", "drawn by Ore until its web view has");
    assert_eq!(s.say(message, 0, PageEvent::Drawn), (true, Vec::new()));
    assert_eq!(s.shows(message), "shown 900");
}

#[test]
fn the_next_message_shows_in_the_web_view_of_the_one_before() {
    let (mut s, first) = Setup::shown(FakeWeb::default());
    let second = s.give(1, designed());
    s.pages.place(second, LIGHT, FRAME);
    s.until(&[second], |s| s.shows(second) == "loading");
    let given: Vec<usize> = s.log().opened.iter().map(|opening| opening.shown.len()).collect();
    assert_eq!(given, [2], "none made as it opens");

    // What the page before still says or asks means nothing for this one.
    s.tell(second, 0, ViewEvent::Page(FIRST, PageEvent::Laid { height: 900.0, spills: false }));
    s.tell(second, 0, ViewEvent::Page(FIRST, PageEvent::Drawn));
    assert_eq!((s.shows(first), s.shows(second)), ("drawn".to_owned(), "loading".to_owned()));
    assert_eq!(answered(&s.ask(second, 0, FIRST, 0)), Served::Missing);
    s.show(second, 0, 500.0);
}

#[test]
fn a_page_read_otherwise_is_made_again_in_the_same_web_view() {
    let (mut s, message) = Setup::shown(FakeWeb::default());
    assert!(!s.pages.place(message, LIGHT, [0.0; 4]), "only moved");
    let dark = Look { scheme: ColorScheme::Dark, ..LIGHT };
    assert!(s.pages.place(message, dark, FRAME));
    s.refresh(&[message]);
    assert_ne!(s.shows(message), "shown 900", "never in the light meanwhile");
    s.until(&[message], |s| s.log().opened[0].shown.len() == 2);
    assert_eq!(s.shows(message), "loading");

    // Its message says otherwise now, read again.
    let body = Body { html: Some(r#"<p bgcolor="red">Sold out</p>"#.to_owned()), ..Body::default() };
    assert!(s.bodies.downloaded(message, Ok(body)));
    s.until(&[message], |s| s.log().opened[0].shown.len() == 3);
    assert!(s.log().opened[0].page().html().contains("Sold out"));
    assert_eq!(s.log().opened.len(), 1);
}

#[test]
fn a_pages_pictures_come_from_its_message_and_from_the_web_only_where_that_loads() {
    let (mut s, message) = Setup::shown(FakeWeb::with(HERO, GIF));
    let [logo, hero, dot] = [0, 1, 2].map(|id| s.ask(message, 0, FIRST, id));
    assert_eq!(answered(&logo), Served::Picture { mime_type: "image/png", bytes: PNG.to_vec() });
    assert_eq!(answered(&hero), Served::Missing, "the web waits for the person");
    assert_eq!(answered(&dot), Served::Missing);
    assert_eq!(answered(&s.ask(message, 0, FIRST, 9)), Served::Missing, "the page names no such picture");

    s.loads_web = true;
    s.until(&[message], |s| s.log().opened[0].shown.len() == 2);
    s.refresh(&[message]);
    assert_eq!(s.log().opened[0].shown.len(), 2, "made again once, to ask for them");
    let again = s.log().opened[0].page().id();
    assert_ne!(again, FIRST);
    let [hero, dot] = [1, 2].map(|id| s.ask(message, 0, again, id));
    s.until(&[message], |s| s.bodies.is_settled() && s.pages.waiting.is_empty());
    assert_eq!(answered(&hero), Served::Picture { mime_type: "image/gif", bytes: GIF.to_vec() });
    assert_eq!(answered(&dot), Served::Missing, "the web had none there");

    s.loads_web = false;
    s.until(&[message], |s| s.log().opened[0].shown.len() == 3);
    let without = s.log().opened[0].page().id();
    assert_eq!(answered(&s.ask(message, 0, without, 1)), Served::Missing, "the person loads them no more");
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
fn where_no_web_view_can_open_ore_draws_every_page_and_says_why_once() {
    let mut s = setup(FakeWeb::default());
    let message = s.give(0, designed());
    s.pages.place(message, LIGHT, FRAME);
    s.until(&[message], |s| s.pages.pages.contains_key(&message));
    let why = Error::Failed("no runtime".to_owned());
    s.log().fails = Some(why.clone());
    s.log().hosted = true;
    assert_eq!(s.rest(&[message]), (true, vec![Heard::Failed(why)]));
    assert_eq!(s.shows(message), "drawn");
    assert!(!s.pages.can_show() && s.pages.next_host().is_none());
    assert_eq!(s.rest(&[message]), (false, Vec::new()));
}

#[test]
fn ore_draws_a_page_whose_web_view_ended_and_the_next_shows_in_it_again() {
    let (mut s, message) = Setup::shown(FakeWeb::default());
    assert_eq!(s.tell(message, 0, ViewEvent::Gone), (true, Vec::new()));
    assert_eq!(s.shows(message), "drawn");
    let next = s.give(1, designed());
    s.pages.place(next, LIGHT, FRAME);
    s.until(&[next], |s| s.shows(next) == "loading");
    assert_eq!(s.log().opened.len(), 1);
}

#[test]
fn web_views_no_page_needs_go_once_the_window_is_at_rest_all_but_one_for_the_next() {
    let mut s = Setup::ready(FakeWeb::default());
    let messages = [0, 1, 2].map(|n| s.give(n, designed()));
    for message in messages {
        s.pages.place(message, LIGHT, FRAME);
    }
    s.until(&messages, |s| messages.iter().all(|&message| s.is_made(message)));
    let loading = |s: &Setup| messages.iter().filter(|&&message| s.shows(message) == "loading").count();
    assert_eq!(loading(&s), 1, "in the one there is");
    assert_eq!(s.log().opened.len(), 1, "no other opens as they come in");
    for opened in [2, 3] {
        s.rest(&messages);
        assert_eq!(s.log().opened.len(), opened, "one at a time");
    }
    assert_eq!(loading(&s), 3);

    let open = |s: &Setup| s.log().opened.iter().filter(|opening| opening.is_open).count();
    s.refresh(&[]);
    assert!(s.pages.pages.is_empty() && s.pages.placed.is_empty());
    assert_eq!(open(&s), 3, "not while the next message comes in");
    for left in [2, 1, 1] {
        s.rest(&[]);
        assert_eq!(open(&s), left);
    }
    s.keeps_one = false;
    s.rest(&[]);
    assert_eq!((open(&s), s.pages.next_due(s.now)), (0, None), "none once Ore draws the person's mail");
}

#[test]
fn only_the_newest_of_a_long_conversation_are_in_web_views() {
    let mut s = Setup::ready(FakeWeb::default());
    let messages: Vec<MessageId> = (0..=MOST).map(|n| s.give(n, designed())).collect();
    for &message in &messages {
        s.pages.place(message, LIGHT, FRAME);
    }
    s.until(&messages, |s| s.pages.pages.len() == MOST);
    s.until(&messages, |s| messages[1..].iter().all(|&message| s.is_made(message)));
    for _ in 0..=MOST {
        s.rest(&messages);
    }
    assert_eq!(s.log().opened.len(), MOST);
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
    let is_open = || engine.0.borrow().opened.len() == 1;
    frames_until(&mut rt, &woken, is_open);
    rt.click(&format!("message-{}", message.0));
    frames_until(&mut rt, &woken, || !engine.0.borrow().opened[0].shown.is_empty());
    tell(&mut rt, engine, PageEvent::Laid { height: 2400.0, spills: false });
    tell(&mut rt, engine, PageEvent::Drawn);
    (rt, woken, message)
}

/// Draws frames until `done`, as work finishes and the window's clock goes on.
fn frames_until(rt: &mut Runtime<App>, woken: &Receiver<()>, done: impl Fn() -> bool) {
    for _ in 0..400 {
        testing::settle(rt, woken);
        if done() {
            return;
        }
        woken.recv_timeout(Duration::from_millis(5)).unwrap_or(());
    }
    panic!("it never came to that");
}

/// Has `event` heard from the page `engine`'s web view shows, and the window look again.
fn tell(rt: &mut Runtime<App>, engine: &Fake, event: PageEvent) {
    {
        let log = engine.0.borrow();
        let opening = log.opened.last().expect("a web view");
        (opening.told)(ViewEvent::Page(opening.page().id(), event));
    }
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
    assert!(matches!(rt.state.web_page(message), WebPage::Drawn), "and its page is let go of");
}

#[test]
fn what_is_chosen_applies_to_the_message_open() {
    let engine = Fake::default();
    let (mut rt, woken, message) = window(&engine);
    rt.update(|app, _| app.make_choice(Choice::Renderer(Renderer::Ore)));
    testing::settle(&mut rt, &woken);
    assert!(rt.native_views().is_empty());
    let body = format!("reader-body-{}", message.0);
    assert!(rt.elements().iter().any(|element| element.key.as_deref() == Some(&body)), "Ore draws it");
    frames_until(&mut rt, &woken, || !engine.0.borrow().opened[0].is_open);
}

#[test]
fn a_key_with_ctrl_is_a_command_only_where_ctrl_makes_one() {
    let PageEvent::Key(press) = key("n", "KeyN", true) else { unreachable!() };
    let on_mac = KeyPlatform::current() == KeyPlatform::Mac;
    let expected = if on_mac { Key::Text("n".to_owned()) } else { Key::Command('n') };
    assert_eq!(key_event(&press).map(|event| event.key.clone()), Some(expected));
}
