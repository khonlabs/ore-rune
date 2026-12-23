//! Pages drawn headless, as a window draws them: what is on them, where, and what pressing,
//! selecting and copying do.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use ore_core::document::ImageSource;
use ore_ui::{Contrast, PaneStyle, Theme};
use rune::clipboard::MemoryClipboard;
use rune::memo::MemoVerifyMode;
use rune::{Cx, ElementInfo, Env, ImageCache, Key, KeyEvent, Mods, Runtime};

use super::*;

mod copying;
mod keeping;
mod links;
mod pictures;
mod setting;

/// What the pages under test are drawn for.
pub(crate) struct Host {
    document: Document,
    /// The pictures that came, by their place among the page's.
    pictures: HashMap<SourceId, rune::Image>,
    /// Whether those that didn't are known not to.
    settled: bool,
    loads_web: bool,
    follows: bool,
    dark: bool,
    scale: TextScale,
    room: Room,
    shows_trimmed: bool,
    theme: Theme,
    /// Where the person went, and the menus they asked for.
    followed: Vec<String>,
    asked: Vec<ImageSource>,
    /// How often a drawing asked how far a picture has come.
    looks: Cell<usize>,
}

impl Host {
    pub fn of(html: &str) -> Self {
        Self {
            document: ore_mime::document::from_html(html),
            pictures: HashMap::new(),
            settled: true,
            loads_web: true,
            follows: true,
            dark: false,
            scale: TextScale::ACTUAL,
            room: Room::Across,
            shows_trimmed: false,
            theme: Theme::ore(),
            followed: Vec::new(),
            asked: Vec::new(),
            looks: Cell::new(0),
        }
    }

    fn scheme(&self) -> &Scheme {
        self.theme.scheme(self.dark, Contrast::Standard, PaneStyle::Separate)
    }

    /// The page in a window `width` points wide.
    pub fn open(self, width: f32) -> Runtime<Self> {
        let mut rt = self.window(width);
        rt.verify_memos(MemoVerifyMode::Strict { every: 1 });
        rt.frame(0.0);
        rt
    }

    /// A window `width` points wide, nothing drawn in it yet. Opened by [`open`](Self::open), it
    /// draws the page anew beside each drawing it keeps, and fails where they differ.
    fn window(self, width: f32) -> Runtime<Self> {
        Runtime::new(self, window, (width, 800.0), Env { system_dark: false, scale: 1.0 })
    }

    /// With its `n`th picture here: grey, and so large.
    pub fn with_picture(mut self, n: u32, [width, height]: [u32; 2]) -> Self {
        let (wake, woken) = mpsc::channel();
        let cache = ImageCache::new(Arc::new(move || wake.send(()).unwrap_or(())));
        let picture = cache.rgba(width, height, [128, 128, 128, 255].repeat((width * height) as usize));
        while !picture.is_ready() {
            woken.recv_timeout(Duration::from_secs(10)).expect("a picture decodes");
        }
        self.pictures.insert(SourceId(n), picture);
        self
    }
}

#[derive(Clone, Copy, Debug)]
struct Drawn;

impl Source<Host> for Drawn {
    fn key(self, part: &str) -> String {
        part.to_owned()
    }

    fn picture(self, host: &Host, source: SourceId) -> Picture<'_> {
        host.looks.set(host.looks.get() + 1);
        match host.pictures.get(&source) {
            Some(picture) => Picture::Loaded(picture),
            None if host.settled => Picture::Unavailable,
            None => Picture::Pending,
        }
    }

    fn loads_remote_images(self, host: &Host) -> bool {
        host.loads_web
    }

    fn follows_links(self) -> bool {
        true
    }

    fn follow(self, host: &mut Host, href: &Href, _: &mut Tx) {
        host.followed.push(href.to_string());
    }

    fn has_picture_menu(self) -> bool {
        true
    }

    fn open_picture_menu(self, host: &mut Host, picture: &ImageSource, _: PointerPress) {
        host.asked.push(picture.clone());
    }

    fn shows_trimmed(self, host: &Host) -> bool {
        host.shows_trimmed
    }

    fn turn_trimmed(self, host: &mut Host) {
        host.shows_trimmed = !host.shows_trimmed;
    }
}

/// As [`Drawn`], in a place for writing: its links are only read.
#[derive(Clone, Copy, Debug)]
struct Read;

impl Source<Host> for Read {
    fn key(self, part: &str) -> String {
        part.to_owned()
    }

    fn picture(self, _: &Host, _: SourceId) -> Picture<'_> {
        Picture::Unavailable
    }

    fn loads_remote_images(self, _: &Host) -> bool {
        true
    }
}

fn window(host: &Host, _: &mut Cx<Host>) -> El {
    let (document, room, scheme, scale) = (&host.document, host.room, host.scheme(), host.scale);
    let page = if host.follows {
        view(host, Drawn, document, Amount::Fresh, room, scheme, scale)
    } else {
        view(host, Read, document, Amount::Fresh, room, scheme, scale)
    };
    col().w_full().child(page)
}

/// The page `html`, in a window 600 points wide.
fn open(html: &str) -> Runtime<Host> {
    Host::of(html).open(600.0)
}

/// Draws what changed, to its end.
fn settle(rt: &mut Runtime<Host>) {
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);
}

/// The element that `is` it, as drawn.
fn find(rt: &Runtime<Host>, is: impl Fn(&ElementInfo) -> bool) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|element| !element.exiting && is(element))
}

fn keyed(rt: &Runtime<Host>, key: &str) -> ElementInfo {
    find(rt, |element| element.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} shows"))
}

/// The text that reads `words`, its lines run together.
fn words(rt: &Runtime<Host>, words: &str) -> ElementInfo {
    let is_it = |text: &str| text == words || text.replace('\n', "") == words;
    find(rt, |element| element.text.as_deref().is_some_and(is_it)).unwrap_or_else(|| panic!("{words} shows"))
}

/// The lines `words` are drawn on.
fn lines(rt: &Runtime<Host>, of: &str) -> Vec<String> {
    words(rt, of).text.unwrap_or_default().split('\n').map(str::to_owned).collect()
}

fn shows(rt: &Runtime<Host>, words: &str) -> bool {
    find(rt, |element| element.text.as_deref() == Some(words)).is_some()
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.0
}

/// Selects from one point to another and copies what is between.
fn copied(rt: &mut Runtime<Host>, from: (f32, f32), to: (f32, f32)) -> String {
    let clipboard: MemoryClipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(to.0, to.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(to.0, to.1);
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent { key: Key::Text("c".to_owned()), mods: Mods { cmd: true, ..Mods::default() } });
    rt.frame(1.0 / 60.0);
    clipboard.text().unwrap_or_default().to_string()
}
