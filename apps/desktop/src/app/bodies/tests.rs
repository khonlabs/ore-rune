use std::sync::{Arc, mpsc};
use std::time::Duration;

use ore_calendar::store::CalendarChanges;
use ore_core::{Body, InlineImage, MailStore, MessageId, NewMessage, Scope, fixture};
use ore_feature_reader::{Picture, Reading};
use ore_mime::document::from_text;

use super::*;
use crate::app::disk::{Disk, Done, Source};
use crate::app::fake_web::FakeWeb;
use crate::testing::photograph;

/// A picture 4 by 2 points, and the same written into a page.
const PICTURE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"/>"#;
const PICTURE_DATA_URL: &str =
    "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI0IiBoZWlnaHQ9IjIiLz4=";

/// Bodies over the demo store, saved to a disk in memory, waking a channel the test waits on.
struct Setup {
    bodies: Bodies,
    disk: Disk,
    store: MailStore,
    web: Arc<FakeWeb>,
    woken: mpsc::Receiver<()>,
    /// The messages read for their words alone, as the assistant's chat asks.
    read: Vec<MessageId>,
    /// What shows the messages' pages.
    renderer: Renderer,
}

fn setup(web: FakeWeb) -> Setup {
    let web = Arc::new(web);
    let wake = Wake::default();
    let (woke, woken) = mpsc::channel();
    // Once a test is over, nobody listens.
    wake.set(Arc::new(move || woke.send(()).unwrap_or(())));
    let mut disk = Disk::start(Source::Memory, wake.clone());
    let mut store = fixture::demo();
    disk.save(store.take_changes(), CalendarChanges::default());
    Setup { bodies: Bodies::new(web.clone(), wake), disk, store, web, woken, read: Vec::new(), renderer: Renderer::Ore }
}

impl Setup {
    /// The newest inbox message, its body now `body`.
    fn open(&mut self, body: Body) -> MessageId {
        let message = self.store.messages_in(Scope::AllInboxes)[0];
        self.store.set_body(message, body).unwrap();
        self.disk.save(self.store.take_changes(), CalendarChanges::default());
        message
    }

    /// What the window does each frame: takes in the bodies the disk read, then refreshes.
    fn refresh(&mut self, shown: &[MessageId], allows_web: bool) -> bool {
        let mut changed = false;
        let finished = self.disk.finished();
        for done in finished {
            if let Done::Body(message, body) = done {
                changed |= self.bodies.arrived(message, body.unwrap());
            }
        }
        self.bodies.refresh(&mut self.disk, shown, &self.read, |_| None, |_| allows_web, self.renderer) | changed
    }

    /// Refreshes until everything asked for has come, as the window does each time it's woken. True when the
    /// last of it changed what the reader draws.
    fn settle(&mut self, shown: &[MessageId], allows_web: bool) -> bool {
        loop {
            let changed = self.refresh(shown, allows_web);
            if self.bodies.is_settled() {
                return changed;
            }
            self.woken.recv_timeout(Duration::from_secs(10)).expect("finished work wakes the window");
        }
    }

    fn document(&self, message: MessageId) -> Option<&Document> {
        self.bodies.reading(message).document()
    }

    fn asked(&self) -> Vec<String> {
        self.web.asked()
    }
}

fn page(html: &str) -> Body {
    Body { html: Some(html.to_owned()), ..Body::default() }
}

fn picture(content_id: &str) -> InlineImage {
    InlineImage { content_id: content_id.to_owned(), mime_type: "image/svg+xml".to_owned(), data: Arc::from(PICTURE) }
}

fn is_drawn(picture: Picture<'_>) -> bool {
    matches!(picture, Picture::Loaded(image) if image.is_ready())
}

#[test]
fn a_body_comes_from_the_disk_and_shows_once_read() {
    let mut t = setup(FakeWeb::default());
    let open = t.open(Body::text("Lunch at noon?"));
    assert!(!t.refresh(&[open], false), "asked of the disk: nothing to draw yet");
    assert!(matches!(t.bodies.reading(open), Reading::Pending));
    t.settle(&[open], false);
    assert_eq!(t.document(open), Some(&from_text("Lunch at noon?")));
    assert!(!t.refresh(&[open], false), "nothing changed since");
}

#[test]
fn a_short_body_is_read_on_the_frame_it_arrives() {
    let mut t = setup(FakeWeb::default());
    let open = t.open(Body::text("Lunch at noon?"));
    t.refresh(&[open], false);
    assert!(t.bodies.arrived(open, Some(Body::text("Lunch at noon?"))), "it changes what the reader draws");
    assert_eq!(t.document(open), Some(&from_text("Lunch at noon?")));
    assert!(!t.bodies.arrived(open, Some(Body::text("Again"))), "a body comes once");
}

#[test]
fn a_long_body_is_read_on_a_worker_while_nothing_shows() {
    let mut t = setup(FakeWeb::default());
    let long = "A long day of words. ".repeat(READ_AT_ONCE / 20);
    let open = t.open(Body::text(long.clone()));
    t.refresh(&[open], false);
    assert!(!t.bodies.arrived(open, Some(Body::text(long.clone()))), "not read yet");
    assert!(matches!(t.bodies.reading(open), Reading::Pending));
    assert!(!t.bodies.is_settled());
    t.settle(&[open], false);
    assert_eq!(t.document(open), Some(&from_text(&long)));
}

#[test]
fn a_message_without_a_body_shows_its_preview() {
    let mut t = setup(FakeWeb::default());
    let message = t.store.messages_in(Scope::AllInboxes)[0];
    let new = NewMessage::from(t.store.message(message).unwrap().clone());
    let bodiless = t.store.ingest(NewMessage { message_id: None, ..new }).unwrap();
    t.disk.save(t.store.take_changes(), CalendarChanges::default());
    t.settle(&[bodiless], false);
    assert!(matches!(t.bodies.reading(bodiless), Reading::Unavailable));
}

#[test]
fn pictures_of_the_message_itself_show_at_once() {
    let mut t = setup(FakeWeb::default());
    let html = format!(
        r#"<img src="cid:chart@x" alt="Chart"><img src="{PICTURE_DATA_URL}" alt="Dot"><img src="cid:gone@x" alt="Gone">"#
    );
    let open = t.open(Body { images: vec![picture("chart@x")], ..page(&html) });
    t.settle(&[open], false);
    assert!(is_drawn(t.bodies.picture(open, SourceId(0))), "a part of the message");
    assert!(is_drawn(t.bodies.picture(open, SourceId(1))), "written into the page");
    assert!(matches!(t.bodies.picture(open, SourceId(2)), Picture::Unavailable), "a part the message lacks");
    assert!(t.asked().is_empty());
}

/// The picture `data` is, as a message carrying it shows it.
fn carried(data: Vec<u8>) -> rune::Image {
    let mut t = setup(FakeWeb::default());
    let carried = InlineImage { data: data.into(), ..picture("doi@x") };
    let open = t.open(Body { images: vec![carried], ..page(r#"<img src="cid:doi@x" alt="Doi">"#) });
    t.settle(&[open], false);
    let Picture::Loaded(shown) = t.bodies.picture(open, SourceId(0)) else { panic!("it is there") };
    shown.clone()
}

#[test]
fn a_photograph_larger_than_is_drawn_is_decoded_smaller_and_keeps_its_size_on_the_page() {
    // As a phone held either way and a 24-megapixel camera take one.
    for ([wide, tall], decoded) in [([4032, 3024], 1536), ([3024, 4032], 2731), ([6000, 4000], 1365)] {
        let shown = carried(photograph(wide, tall));
        assert_eq!(shown.size(), Some([2048, decoded]), "{:?}", shown.error());
        assert_eq!(shown.intrinsic_size(), Some([wide as f32, tall as f32]));
    }
    // One no larger is as it came, a newsletter's long one too.
    for size @ [wide, tall] in [[1200, 800], [1200, 4000]] {
        assert_eq!(carried(photograph(wide, tall)).size(), Some(size));
    }
}

#[test]
fn a_drawing_in_lines_is_made_no_larger_than_it_says() {
    let shown = carried(PICTURE.to_vec());
    assert_eq!(shown.intrinsic_size(), Some([4.0, 2.0]));
    assert!(shown.size().is_some_and(|[wide, _]| wide < 64), "{:?}", shown.size());
}

#[test]
fn a_moving_picture_goes_on_moving_however_large() {
    for wide in [40, 3000] {
        let shown = carried(moving(wide, 20));
        assert!(shown.is_animated() && shown.frame_count() == 2, "{wide}: {:?}", shown.error());
        assert_eq!(shown.size().map(|[across, _]| across), Some(u32::from(wide.min(2048))));
        assert_eq!(shown.intrinsic_size(), Some([f32::from(wide), 20.0]));
    }
}

/// A GIF `wide` by `tall` of two frames, a dot of each of its two colours.
fn moving(wide: u16, tall: u16) -> Vec<u8> {
    const TWO_COLOURS: [u8; 3] = [0x80, 0, 0];
    const A_TENTH_OF_A_SECOND: [u8; 8] = [0x21, 0xf9, 4, 0, 10, 0, 0, 0];
    const A_DOT: [u8; 10] = [0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0];
    let frame = |dot: u8| [&A_TENTH_OF_A_SECOND[..], &A_DOT, &[2, 2, dot, 1, 0]].concat();
    let size = [wide.to_le_bytes(), tall.to_le_bytes()].concat();
    let colours = [0xff, 0, 0, 0, 0, 0xff];
    [b"GIF89a", &size[..], &TWO_COLOURS, &colours, &frame(0x44), &frame(0x4c), &[0x3b]].concat()
}

#[test]
fn a_file_that_says_it_is_larger_than_any_photograph_isnt_decoded() {
    let mut claims = photograph(1, 1);
    claims[16..24].copy_from_slice(&[60_000u32.to_be_bytes(), 60_000u32.to_be_bytes()].concat());
    let mut t = setup(FakeWeb::default());
    let bomb = InlineImage { data: claims.into(), ..picture("bomb@x") };
    let open = t.open(Body { images: vec![bomb], ..page(r#"<img src="cid:bomb@x" alt="Words">"#) });
    t.settle(&[open], false);
    let Picture::Loaded(shown) = t.bodies.picture(open, SourceId(0)) else { panic!("it is there") };
    assert!(shown.error().is_some(), "its words show");
}

#[test]
fn pictures_on_the_web_wait_for_the_person() {
    let logo = "https://x.example/logo.svg";
    let gone = "https://x.example/gone.png";
    let mut t = setup(FakeWeb::with(logo, PICTURE));
    let open = t.open(page(&format!(r#"<img src="{logo}" alt="Logo"><img src="{gone}" alt="Gone">"#)));

    t.settle(&[open], false);
    assert!(matches!(t.bodies.picture(open, SourceId(0)), Picture::Pending));
    assert!(t.asked().is_empty(), "nothing goes to the web before the person allows it");

    assert!(t.settle(&[open], true), "the last to come has the page drawn with them all");
    assert!(is_drawn(t.bodies.picture(open, SourceId(0))));
    assert!(matches!(t.bodies.picture(open, SourceId(1)), Picture::Unavailable), "the web didn't give it");
    assert_eq!(t.asked(), [gone, logo]);

    assert!(!t.settle(&[open], true), "nothing came since");
    assert_eq!(t.asked().len(), 2, "each picture is asked for once");
}

#[test]
fn the_last_few_messages_shown_are_kept_and_older_ones_let_go() {
    let mut t = setup(FakeWeb::default());
    let messages = t.store.messages_in(Scope::AllMail);
    assert!(messages.len() > KEPT + 1);
    for message in &messages[..=KEPT] {
        t.settle(&[*message], false);
    }
    assert!(!t.bodies.kept.contains_key(&messages[0]), "shown before the last {KEPT}: let go");
    assert!(messages[1..=KEPT].iter().all(|message| t.document(*message).is_some()));

    t.settle(&[messages[0]], false);
    assert!(t.document(messages[0]).is_some(), "shown again, it's read again");
}

#[test]
fn a_pictures_bytes_are_kept_only_while_a_web_view_shows_its_message() {
    const HERO: &str = "https://cdn.example/hero.svg";
    let mut t = setup(FakeWeb::with(HERO, PICTURE));
    let open = t.open(page(&format!(r##"<table bgcolor="#eeeeee"><tr><td><img src="{HERO}"></td></tr></table>"##)));
    t.settle(&[open], true);
    let source = t.document(open).expect("read").sources()[0].clone();
    let bytes = |t: &Setup| match t.bodies.picture_bytes(open, SourceId(0), &source) {
        PictureBytes::Here(bytes) => bytes.to_vec(),
        PictureBytes::Coming | PictureBytes::Missing => Vec::new(),
    };
    assert!(is_drawn(t.bodies.picture(open, SourceId(0))) && bytes(&t).is_empty(), "Ore's decoded it");

    t.renderer = Renderer::WebView;
    t.settle(&[open], true);
    assert_eq!(bytes(&t), PICTURE);
    assert!(is_drawn(t.bodies.picture(open, SourceId(0))), "Ore draws it until the web view does");
    assert_eq!(t.asked(), [HERO, HERO], "once for each");

    t.renderer = Renderer::Ore;
    t.settle(&[open], true);
    assert!(bytes(&t).is_empty());
    assert_eq!(t.asked().len(), 2);
}
