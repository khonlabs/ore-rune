//! Mail designed as a page, end to end: each page in `designed/` is read as a body arrives
//! (`ore_mime`), drawn by the reader in Ore's window and measured where it lands, in the light and
//! the dark, in the window as Ore opens and as narrow as Ore lets it be. Each is a kind of
//! designed mail people get: a service's monthly report of cards and figures, a letter from
//! Outlook, a newsletter with dark styles of its own, a Thai bill, a banner over a picture, a
//! sign-in code laid out on tables with gutters in points, one of its rows left for the browser to
//! start, its legal links in spaced capitals with dots between them, and an account's security
//! alert on tables its page gave no widths, as wide as what they hold, and a job alert of links set
//! as boxes, round tables whose cells hold links of their own and round words between dots, and
//! round a promo half of which is a picture's column. The pages are made up for these tests.
//!
//! Every page, every way: nothing drawn past the body's sides, no words cut short, and a page that
//! sets colours of its own on the page of the scheme it reads in. Where words sit and the colour
//! they are in is read from the body as drawn: a text spans its box's width whatever side its
//! lines keep to, and its runs are drawn in their own colours over the box's ink.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ore_core::document::plain;
use ore_core::{Body, MessageId};
use ore_feature_settings::{Appearance, Choice};
use ore_mime::document::from_html;
use ore_mime::enclosing::enclosable;
use ore_ui::{Contrast, PaneStyle};
use rune::{Color, ElementInfo, Key, KeyEvent, Mods, Runtime};
use rune_kit::Kit;

use crate::app::App;
use crate::app::fake_web::FakeWeb;
use crate::testing::{click, rows, window_sized};

const REPORT: &str = include_str!("designed/report.html");
const OUTLOOK: &str = include_str!("designed/outlook.html");
const NEWSLETTER: &str = include_str!("designed/newsletter.html");
const THAI_INVOICE: &str = include_str!("designed/thai-invoice.html");
const BANNER: &str = include_str!("designed/banner.html");
const SIGN_IN: &str = include_str!("designed/sign-in-code.html");
const ALERT: &str = include_str!("designed/account-alert.html");
const JOB_ALERT: &str = include_str!("designed/job-alert.html");
/// The links at the foot of the sign-in page as it writes them, with dots between them.
const LEGAL: [&str; 3] = ["Privacy Notice", "Support", "Terms of Service"];

/// The window as Ore opens, and as narrow as Ore lets it be.
pub(super) const WIDE: (f32, f32) = crate::SIZE;
pub(super) const NARROW: (f32, f32) = (crate::MIN_SIZE.0, crate::SIZE.1);

/// A window with more room than the widest page here asks for.
const ROOMY: (f32, f32) = (1800.0, crate::SIZE.1);

/// Each way a page is read: in the light and the dark, wide and narrow.
pub(super) const WAYS: [(Appearance, (f32, f32)); 4] =
    [(Appearance::Light, WIDE), (Appearance::Dark, WIDE), (Appearance::Light, NARROW), (Appearance::Dark, NARROW)];

/// A page open in the reader, as the newest message of the demo.
pub(super) struct Read {
    pub(super) rt: Runtime<App>,
    pub(super) open: MessageId,
    pub(super) dark: bool,
    pub(super) elements: Vec<ElementInfo>,
    /// The body as drawn: its width and height in pixels, and their sRGB bytes.
    pub(super) drawn: (usize, usize, Vec<u8>),
}

/// `page` read as the newest message's body, in a window `size` wide in `appearance`.
pub(super) fn read(page: &str, (appearance, size): (Appearance, (f32, f32))) -> Read {
    let (mut rt, woken) = window_sized(App::demo(Arc::new(FakeWeb::default()), None), size);
    rt.update(|app, _| app.make_choice(Choice::Appearance(appearance)));
    let open = rows(&rt.state)[0];
    rt.state.store.set_body(open, Body { html: Some(page.to_owned()), ..Body::default() }).unwrap();
    click(&mut rt, &woken, &format!("message-{}", open.0));
    // The reader rests open, as it is read, before anything is measured.
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let (elements, drawn) = (rt.elements(), drawn(&mut rt, open));
    Read { rt, open, dark: appearance == Appearance::Dark, elements, drawn }
}

/// The body of `open` as drawn now: its width and height in pixels, and their sRGB bytes.
fn drawn(rt: &mut Runtime<App>, open: MessageId) -> (usize, usize, Vec<u8>) {
    let pixels = rt.capture_subtree_pixels(&format!("reader-body-{}", open.0)).expect("the body draws");
    let (width, height, bytes) = pixels.to_rgba().expect("its pixels");
    (width as usize, height as usize, bytes)
}

impl Read {
    /// Where the page is drawn.
    pub(super) fn body(&self) -> &ElementInfo {
        let key = format!("reader-body-{}", self.open.0);
        self.elements.iter().find(|e| e.key.as_deref() == Some(key.as_str())).expect("the body shows")
    }

    /// Everything drawn within the body, but what is on its way out.
    pub(super) fn within(&self) -> Vec<&ElementInfo> {
        let body = self.elements.iter().position(|e| std::ptr::eq(e, self.body())).expect("the body");
        let under = |mut at: usize| {
            while let Some(parent) = self.elements[at].parent {
                if parent == body {
                    return true;
                }
                at = parent;
            }
            false
        };
        let shown = |at: &usize| under(*at) && !self.elements[*at].exiting;
        (0..self.elements.len()).filter(shown).map(|at| &self.elements[at]).collect()
    }

    /// The text that reads `words`, as drawn in the body.
    pub(super) fn text(&self, words: &str) -> &ElementInfo {
        self.within().into_iter().find(|e| reads(e, words)).unwrap_or_else(|| panic!("{words:?} shows"))
    }

    /// Where the link to `address` is drawn.
    fn link(&self, address: &str) -> [f32; 4] {
        let link = self.within().into_iter().find(|e| e.key.as_deref() == Some(address));
        link.unwrap_or_else(|| panic!("a link to {address} shows")).rect
    }

    /// The boxes filled with `colour` (`#rrggbb`), in reading order.
    pub(super) fn filled(&self, colour: &str) -> Vec<&ElementInfo> {
        let colour = format!("{colour}ff");
        self.within().into_iter().filter(|e| e.text.is_none() && e.fill.hex() == colour).collect()
    }

    /// The first box filled with `colour`.
    pub(super) fn box_of(&self, colour: &str) -> [f32; 4] {
        self.filled(colour).first().unwrap_or_else(|| panic!("a box is filled {colour}")).rect
    }

    /// The pixels of the body that `text`'s box covers, left, top, right and bottom, and the
    /// pixels to a point.
    fn area(&self, text: &str) -> ([usize; 4], f32) {
        let (width, height, _) = self.drawn;
        let [bx, by, bw, _] = self.body().rect;
        let scale = width as f32 / bw;
        let [x, y, w, h] = self.text(text).rect;
        let to = |at: f32, most: usize| ((at * scale).round().max(0.0) as usize).min(most - 1);
        ([to(x - bx, width), to(y - by, height), to(x + w - bx, width), to(y + h - by, height)], scale)
    }

    fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let (width, _, bytes) = &self.drawn;
        let at = (y * width + x) * 4;
        [bytes[at], bytes[at + 1], bytes[at + 2]]
    }

    /// The colour `words` are drawn in, as `#rrggbb`: of the pixels in their box, the one least
    /// like the ground at its corner.
    fn ink(&self, words: &str) -> String {
        let ([left, top, right, bottom], _) = self.area(words);
        let ground = self.pixel(left, top);
        let points = (top..=bottom).flat_map(|y| (left..=right).map(move |x| (x, y)));
        let [r, g, b] = points.map(|(x, y)| self.pixel(x, y)).max_by_key(|&p| apart(p, ground)).expect("pixels");
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// Whether `words` are drawn in `colour` (`#rrggbb`), to within what smoothing their edges
    /// leaves of it.
    pub(super) fn inked(&self, words: &str, colour: &str) -> bool {
        apart(channels(&self.ink(words)), channels(colour)) <= 24
    }

    /// The colour most of `words`' box is drawn in: the ground their glyphs are on.
    fn ground(&self, words: &str) -> [u8; 3] {
        let ([left, top, right, bottom], _) = self.area(words);
        let mut seen: HashMap<[u8; 3], usize> = HashMap::new();
        for (x, y) in (top..=bottom).flat_map(|y| (left..=right).map(move |x| (x, y))) {
            *seen.entry(self.pixel(x, y)).or_default() += 1;
        }
        seen.into_iter().max_by_key(|&(_, pixels)| pixels).map(|(colour, _)| colour).expect("pixels")
    }

    /// Where `words` are drawn across the window: the left and right of their glyphs, in points.
    fn spread(&self, words: &str) -> [f32; 2] {
        let ([left, top, right, bottom], scale) = self.area(words);
        let ground = self.pixel(left, top);
        let inked = |x: &usize| (top..=bottom).any(|y| apart(self.pixel(*x, y), ground) > 96);
        let first = (left..=right).find(inked).unwrap_or_else(|| panic!("{words:?} are drawn"));
        let last = (left..=right).rev().find(inked).expect("drawn");
        let x = self.body().rect[0];
        [x + first as f32 / scale, x + (last + 1) as f32 / scale]
    }

    /// The pages a designed message is drawn on in this window.
    fn page(&self, scheme: Scheme) -> Arc<Kit> {
        let pages = self.rt.state.theme.scheme(self.dark, Contrast::Standard, PaneStyle::Separate).pages.clone();
        match scheme {
            Scheme::Light => pages.light,
            Scheme::Dark => pages.dark,
        }
    }

    /// Where `words` are in the window now, wherever the reader has been scrolled to.
    fn now(&self, words: &str) -> [f32; 4] {
        let shown = self.rt.elements().into_iter().find(|e| !e.exiting && reads(e, words));
        shown.unwrap_or_else(|| panic!("{words:?} show")).rect
    }

    /// Scrolls the reader until `words` are in the middle of it, and where they are then.
    fn scroll_to(&mut self, words: &str) -> [f32; 4] {
        let ([x, y, width, height], _) = self.rt.presented(&format!("reader-{}", self.open.0)).expect("the reader");
        let [_, top, _, tall] = self.now(words);
        self.rt.wheel(x + width / 2.0, y + height / 2.0, y + height / 2.0 - (top + tall / 2.0));
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
        self.now(words)
    }

    /// Presses at `from`, drags to `to` and lets go there.
    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.rt.pointer_move(from.0, from.1);
        self.rt.pointer_down(from.0, from.1);
        self.rt.pointer_move(to.0, to.1);
        self.rt.pointer_up(to.0, to.1);
        self.rt.frame(1.0 / 60.0);
    }

    /// Copies what is selected, as ⌘C does.
    fn copy(&mut self) {
        self.rt.key(KeyEvent { key: Key::Command('c'), mods: Mods { cmd: true, ..Mods::default() } });
        self.rt.frame(1.0 / 60.0);
    }

    /// Looks at the page again, as it is drawn now.
    fn look_again(&mut self) {
        self.elements = self.rt.elements();
        self.drawn = drawn(&mut self.rt, self.open);
    }

    /// Nothing drawn past the body's sides, and none of the page's words cut short: the words
    /// standing in for a picture keep to its frame, cut short where they must.
    pub(super) fn keeps_to_the_body(&self, way: &str) {
        let [x, _, width, _] = self.body().rect;
        for e in self.within() {
            let [left, _, wide, _] = e.rect;
            let what = e.text.clone().unwrap_or_else(|| e.path.clone());
            assert!(
                left >= x - 0.5 && left + wide <= x + width + 0.5,
                "{way}: {what:?} at {:?} past {x}..{}",
                e.rect,
                x + width
            );
            assert!(!e.text_cut || self.stand_in(e).is_some(), "{way}: {what:?} is cut short");
        }
    }

    /// The picture `words` stand in for, in their frame, when they stand in for one that can't show.
    fn stand_in(&self, words: &ElementInfo) -> Option<&ElementInfo> {
        let frame = &self.elements[words.parent?];
        Some(&self.elements[frame.parent?]).filter(|picture| is_picture(picture))
    }
}

/// Whether `text` reads `words`, on however many lines.
fn reads(text: &ElementInfo, words: &str) -> bool {
    text.text.as_deref().is_some_and(|text| text.replace('\n', "") == words)
}

/// Whether `element` is a picture of the page's.
fn is_picture(element: &ElementInfo) -> bool {
    element.key.as_deref().is_some_and(|key| key.starts_with("reader-picture-"))
}

/// How many lines `text` is drawn on.
pub(super) fn lines(text: &ElementInfo) -> usize {
    text.text.as_deref().map_or(0, |text| text.split('\n').count())
}

/// How tall one of the lines of `text` is.
pub(super) fn line(text: &ElementInfo) -> f32 {
    text.rect[3] / lines(text) as f32
}

/// The red, green and blue of a colour written `#rrggbb`, with or without how solid it is after.
fn channels(hex: &str) -> [u8; 3] {
    [1, 3, 5].map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap_or(0))
}

/// What shows of `colour` over `ground`, as solid as it is.
fn over(colour: Color, ground: [u8; 3]) -> [u8; 3] {
    let top = channels(&colour.hex());
    [0, 1, 2].map(|at| (f32::from(top[at]) * colour.a + f32::from(ground[at]) * (1.0 - colour.a)).round() as u8)
}

/// How far apart two colours are: their channels' differences, summed.
fn apart(a: [u8; 3], b: [u8; 3]) -> i32 {
    a.iter().zip(b).map(|(&a, b)| (i32::from(a) - i32::from(b)).abs()).sum()
}

#[derive(Clone, Copy)]
pub(super) enum Scheme {
    Light,
    Dark,
}

/// How a way reads in a failure.
pub(super) fn named((appearance, size): (Appearance, (f32, f32))) -> String {
    format!("{appearance:?} at {} wide", size.0)
}

pub(super) fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.5
}

/// The middle of `rect` across.
pub(super) fn middle([x, _, width, _]: [f32; 4]) -> f32 {
    x + width / 2.0
}

/// The middle of a spread of glyphs.
fn centre([left, right]: [f32; 2]) -> f32 {
    (left + right) / 2.0
}

/// The right edge of `rect`.
pub(super) fn right([x, _, width, _]: [f32; 4]) -> f32 {
    x + width
}

/// Whether `inner` lies within `outer`.
pub(super) fn holds(outer: [f32; 4], inner: [f32; 4]) -> bool {
    let [x, y, w, h] = outer;
    let [ix, iy, iw, ih] = inner;
    ix >= x - 0.5 && iy >= y - 0.5 && ix + iw <= x + w + 0.5 && iy + ih <= y + h + 0.5
}

#[test]
fn a_report_sits_centred_with_its_figures_side_by_side_and_its_table_on_its_grid() {
    for way in WAYS {
        let r = read(REPORT, way);
        let way = named(way);
        r.keeps_to_the_body(&way);
        assert_eq!(r.body().fill, r.page(Scheme::Light).c.page, "{way}: made for a white page");

        // The first card, framed in grey, as wide as the page keeps it or the room lets it be,
        // in the middle.
        let card = r.within().into_iter().find(|e| e.border_color.is_some_and(|c| c.hex() == "#dadce0ff"));
        let card = card.expect("a framed card").rect;
        let (body, [inside, _, inside_right, _]) = (r.body().rect, r.body().inset);
        let room = body[2] - inside - inside_right;
        assert!(near(card[2], room.min(458.0)), "{way}: {card:?} 458 wide, or as wide as the room, {room}");
        assert!(near(middle(card), middle(body)), "{way}: {card:?} in the middle of {body:?}");

        // Two figures on one line, either side of the card's middle, each over its label.
        let (visits, views) = (r.spread("2.4K"), r.spread("31K"));
        assert!(near(r.text("2.4K").rect[1], r.text("31K").rect[1]), "{way}: the figures on one line");
        assert!(visits[1] < middle(card) && views[0] > middle(card), "{way}: {visits:?} and {views:?} either side");
        assert!(near(middle(card) - centre(visits), centre(views) - middle(card)), "{way}: as far either side");
        let label = r.text("Visits (web)");
        assert!(near(centre(r.spread("Visits (web)")), centre(visits)), "{way}: the label under its figure");
        assert!(label.rect[1] > r.text("2.4K").rect[1], "{way}: under it");
        let size = label.text_style.as_ref().map(|style| style.size);
        assert_eq!(size, Some(12.0), "{way}: `font: 400 12px` is 12 points, 400 its weight");

        // A circle over each figure.
        for (colour, figure) in [("#4285f4", visits), ("#34a853", views)] {
            let dot = r.filled(colour);
            let dot = dot.first().unwrap_or_else(|| panic!("{way}: a {colour} circle"));
            let [_, _, w, h] = dot.rect;
            assert!(near(w, 40.0) && near(h, 40.0) && dot.radius >= 19.5, "{way}: {colour} round, 40 across");
            assert!(near(middle(dot.rect), centre(figure)), "{way}: the {colour} circle over its figure");
        }

        // The table: pages down the left, their visits down the right, row by row.
        let pages = ["/tomatoes", "/compost", "/seeds"];
        let counts = ["912", "418", "87"];
        for row in 0..3 {
            let (page, count) = (r.text(pages[row]).rect, r.text(counts[row]).rect);
            assert!(near(r.spread(pages[row])[0], r.spread(pages[0])[0]), "{way}: pages line up on the left");
            assert!(near(r.spread(counts[row])[1], r.spread(counts[0])[1]), "{way}: visits line up on the right");
            assert!(r.spread(counts[row])[0] > middle(card), "{way}: visits on the right of the card");
            assert!(near(page[1], count[1]), "{way}: a page and its visits on one row");
            assert!(row == 0 || page[1] > r.text(pages[row - 1]).rect[1], "{way}: each row under the last");
        }
    }
}

#[test]
fn a_letter_from_outlook_keeps_its_blank_lines_and_its_framed_grid() {
    for way in WAYS {
        let r = read(OUTLOOK, way);
        let way = named(way);
        r.keeps_to_the_body(&way);

        // Its empty paragraphs are blank lines; lines with none between them touch.
        let hello = r.text("Hi all,");
        let line = line(hello);
        let plan = r.text("The planting plan for spring is below. Shout if your bed is missing.").rect;
        let gap = plan[1] - (hello.rect[1] + hello.rect[3]);
        assert!(gap >= 0.75 * line && gap <= 1.5 * line, "{way}: one blank line: {gap} between lines of {line}");
        let (thanks, name) = (r.text("Thanks,").rect, r.text("Malee").rect);
        assert!(near(name[1], thanks[1] + thanks[3]), "{way}: {thanks:?} and {name:?} touch");

        // Its table: a grid of framed cells, a column's cells lined up.
        let [bed, crop, north, peas] = ["Bed", "Crop", "North", "Peas"].map(|words| r.text(words).rect);
        assert!(near(bed[1], crop[1]) && crop[0] > bed[0], "{way}: a row across");
        assert!(near(north[0], bed[0]) && near(peas[0], crop[0]), "{way}: columns line up");
        assert!(north[1] > bed[1] && near(north[1], peas[1]), "{way}: the next row under it");
        let lines = r.within().into_iter().filter(|e| e.text.is_none() && e.fill.a > 0.0).map(|e| e.rect);
        let (across, down): (Vec<_>, Vec<_>) = lines.partition(|[_, _, width, height]| width > height);
        assert_eq!(
            (across.len(), down.len()),
            (4, 3),
            "{way}: a line between each two rows and columns, and round them"
        );
        assert!(across.iter().all(|line| near(line[3], 1.0)), "{way}: {across:?}");
    }
}

/// The newsletter's first column.
const MULCH: &str = "Mulch the empty beds before the first frost, and leave the leaves where the worms can find them.";

#[test]
fn a_newsletter_reads_in_its_own_dark_styles_in_the_dark_and_keeps_its_columns() {
    for way in WAYS {
        let r = read(NEWSLETTER, way);
        let (scheme, sheet, heading, words) = match way.0 {
            Appearance::Dark => (Scheme::Dark, "#1b221d", "#cfe8d6", "#d0d0d0"),
            _ => (Scheme::Light, "#ffffff", "#1d3b2a", "#333333"),
        };
        let wide = way.1 == WIDE;
        let way = named(way);
        r.keeps_to_the_body(&way);
        assert_eq!(r.body().fill, r.page(scheme).c.page, "{way}: on the page of the scheme it reads in");

        // Its sheet, in the scheme's colours, kept to its width in the middle.
        let sheet = r.box_of(sheet);
        assert!(sheet[2] <= 560.0 + 0.5, "{way}: {sheet:?} kept to 560 wide");
        assert!(near(middle(sheet), middle(r.body().rect)), "{way}: in the middle");
        assert!(r.inked("Winter beds", heading), "{way}: its headings in {heading}, not {}", r.ink("Winter beds"));
        assert!(r.inked(MULCH, words), "{way}: its words in {words}, not {}", r.ink(MULCH));

        // Two columns sharing the sheet side by side, one under the other on a small screen, as its
        // media query has them.
        let (winter, swap) = (r.text("Winter beds").rect, r.text("Seed swap").rect);
        if wide {
            assert!(near(winter[1], swap[1]), "{way}: columns side by side");
            assert!(near(swap[0] - winter[0], sheet[2] / 2.0), "{way}: each half of the sheet");
        } else {
            assert!(near(winter[0], swap[0]) && swap[1] > winter[1], "{way}: {swap:?} under {winter:?}");
        }

        // Its button: white words on a green box, in the middle.
        let button = r.box_of("#2f7d4f");
        let label = r.spread("Save a seat");
        assert!(button[0] < label[0] && label[1] < right(button), "{way}: {label:?} on {button:?}");
        assert!(near(centre(label), middle(button)) && near(middle(button), middle(sheet)), "{way}: in the middle");
        assert!(r.inked("Save a seat", "#ffffff"), "{way}: white on green, not {}", r.ink("Save a seat"));
    }
}

/// The bill's title.
const TITLE: &str = "ใบแจ้งค่าบริการประจำเดือนพฤศจิกายน";

#[test]
fn a_thai_bill_wraps_between_its_words_within_its_card_and_lines_up_its_amounts() {
    for way in WAYS {
        let r = read(THAI_INVOICE, way);
        let way = named(way);
        r.keeps_to_the_body(&way);
        assert_eq!(r.body().fill.hex(), "#eef1f5ff", "{way}: on the ground its page gives it");

        // Its card, in the middle, its title on a green band across its top.
        let card = r.box_of("#ffffff");
        assert!(card[2] <= 520.0 + 0.5 && near(middle(card), middle(r.body().rect)), "{way}: {card:?} in the middle");
        let band = r.box_of("#0b6e4f");
        assert!(holds(band, r.text(TITLE).rect) && holds(card, band), "{way}: the title on the band, on the card");
        assert!(r.inked(TITLE, "#ffffff"), "{way}: white on green, not {}", r.ink(TITLE));

        // Its letter, written without spaces between words, wraps within the card.
        let letter = r.within().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("เรียนลูกค้า")));
        let letter = letter.expect("its letter");
        assert!(holds(card, letter.rect), "{way}: {:?} within {card:?}", letter.rect);
        assert!(lines(letter) >= 2, "{way}: on several lines: {:?}", letter.text);

        // Its charges: what each is from the card's left, how much to its right.
        let items = ["ค่าบริการรายเดือน", "ค่าเช่าอุปกรณ์", "ยอดชำระทั้งสิ้น"];
        let amounts = ["599.00", "50.00", "649.00"];
        for row in 0..3 {
            let (item, amount) = (r.spread(items[row]), r.spread(amounts[row]));
            assert!(near(item[0], r.spread(items[0])[0]), "{way}: what each is lines up on the left");
            assert!(item[0] - card[0] < 32.0, "{way}: {item:?} from the card's left, {card:?}");
            assert!(near(amount[1], r.spread(amounts[0])[1]), "{way}: amounts line up on the right");
            assert!(right(card) - amount[1] < 32.0, "{way}: {amount:?} to the card's right, {card:?}");
        }
    }
}

/// The banner's heading.
const OPENS: &str = "The garden opens in March";

#[test]
fn a_banner_holds_its_words_over_its_picture() {
    for way in WAYS {
        let r = read(BANNER, way);
        let way = named(way);
        r.keeps_to_the_body(&way);
        assert_eq!(r.body().fill, r.page(Scheme::Light).c.page, "{way}: made for a white page");

        // The banner, in its colour under its picture, kept to its width in the middle.
        let banner = r.filled("#264653");
        let banner = *banner.first().unwrap_or_else(|| panic!("{way}: its banner"));
        let room = banner.rect;
        assert!(room[2] <= 600.0 + 0.5 && near(middle(room), middle(r.body().rect)), "{way}: {room:?} in the middle");
        let at = r.elements.iter().position(|e| std::ptr::eq(e, banner)).expect("the banner");
        let picture = r.elements.iter().find(|e| e.parent == Some(at) && e.text.is_none() && e.rect == room);
        assert!(picture.is_some(), "{way}: its picture across the whole banner");

        // Its words on it, white and in the middle, under the room it set above them.
        let heading = r.text(OPENS).rect;
        assert!(holds(room, heading) && near(centre(r.spread(OPENS)), middle(room)), "{way}: {heading:?} on it");
        assert!(near(heading[1] - room[1], 48.0), "{way}: 48 points above its words");
        assert!(r.inked(OPENS, "#ffffff"), "{way}: white on it, not {}", r.ink(OPENS));
        let under = r.text("Members come in free; guests pay at the gate.").rect;
        assert!(under[1] >= room[1] + room[3], "{way}: what follows under it");
    }
}

/// The code the sign-in page gives.
const CODE: &str = "482915";
/// What the sign-in page says under the card of its code: the row its page leaves for the browser
/// to start.
const VISIT: &str = "Visit Account Settings to remove any sign-in methods you no longer use.";

#[test]
fn a_sign_in_code_keeps_its_gutters_and_its_rows_one_under_another() {
    for way in WAYS {
        let r = read(SIGN_IN, way);
        let (is_wide, way) = (way.1 == WIDE, named(way));
        r.keeps_to_the_body(&way);
        assert_eq!(r.body().fill, r.page(Scheme::Light).c.page, "{way}: made for a white page");

        // Its sheet, kept to its width in the middle, and its heading on one line in the middle of
        // the sheet.
        let sheet = r.box_of("#f0f0f0");
        assert!(sheet[2] <= 600.0 + 0.5, "{way}: {sheet:?} kept to 600 wide");
        assert!(near(middle(sheet), middle(r.body().rect)), "{way}: {sheet:?} in the middle");
        let heading = r.text("Sign-in Code");
        assert_eq!(lines(heading), 1, "{way}: on one line: {:?}", heading.rect);
        assert!(near(centre(r.spread("Sign-in Code")), middle(sheet)), "{way}: in the middle of the sheet");

        // The card of the code under it, as wide as the gutters leave of the sheet: narrow ones on a
        // small screen, as its media query has them.
        let card = r.box_of("#f9f9f9");
        let between = sheet[2] - 2.0 * if is_wide { 72.0 } else { 8.0 };
        assert!(near(card[2], between), "{way}: {card:?} {between} wide, between the gutters of {sheet:?}");
        assert!(near(middle(card), middle(sheet)), "{way}: in the middle");
        assert!(card[1] >= heading.rect[1] + heading.rect[3], "{way}: {card:?} under the heading");
        assert!(holds(card, r.text(CODE).rect), "{way}: the code on its card");

        // What the page says after the card's row, in a row of its own: under the card, not beside it.
        let visit = r.text(VISIT).rect;
        assert!(visit[1] >= card[1] + card[3], "{way}: {visit:?} under {card:?}");
        assert!(near(centre(r.spread(VISIT)), middle(sheet)), "{way}: in the middle of the sheet");
    }
}

#[test]
fn a_sign_in_codes_words_and_links_are_where_they_are_drawn() {
    let mut r = read(SIGN_IN, (Appearance::Light, WIDE));
    let clipboard = rune::clipboard::memory();
    r.rt.use_clipboard(&clipboard);

    // Dragged across from just before its figures to the end of their line, past the room the
    // page leaves after each, the code is what copies.
    let [left, _] = r.spread(CODE);
    let code = r.scroll_to(CODE);
    let y = code[1] + code[3] / 2.0;
    r.drag((left - 2.0, y), (right(code) - 1.0, y));
    assert_eq!(r.rt.selected_text().as_deref(), Some(CODE));
    r.copy();
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(CODE));

    // A link opens pressed at the end of its words.
    let link = r.scroll_to("Account Settings");
    let (x, y) = (link[0] + link[2] - 2.0, link[1] + link[3] / 2.0);
    r.rt.pointer_move(x, y);
    r.rt.pointer_down(x, y);
    r.rt.pointer_up(x, y);
    r.rt.frame(1.0 / 60.0);
    assert_eq!(r.rt.take_url_requests(), ["https://orchard.example/account/security"]);
}

#[test]
fn a_sign_in_codes_legal_links_share_their_line_with_the_dots_between_them() {
    for way in WAYS {
        let r = read(SIGN_IN, way);
        let name = named(way);
        let line = line(r.text(LEGAL[0]));
        let [privacy, support, terms] =
            ["privacy", "support", "terms"].map(|to| r.link(&format!("https://orchard.example/{to}")));
        let pictures = r.within().into_iter().filter(|e| is_picture(e)).map(|e| e.rect);
        let dots: Vec<[f32; 4]> = pictures.filter(|rect| rect[2] == 4.0).collect();
        let [first, second] = dots[..] else { panic!("{name}: a dot between each two links: {dots:?}") };
        for words in [privacy, support, terms] {
            assert!(near(words[3], line), "{name}: {words:?}, each link whole on a line {line} tall");
        }

        // Each dot 16 points from the words either side of it, within their line.
        let first_line = [privacy[0], privacy[1], right(support) + 20.0 - privacy[0], line];
        assert!(near(right(privacy) + 16.0, first[0]) && near(right(first) + 16.0, support[0]), "{name}: {first:?}");
        assert!(near(right(support) + 16.0, second[0]), "{name}: {second:?} after {support:?}");
        assert!(holds(first_line, first) && holds(first_line, second), "{name}: {dots:?} in {first_line:?}");
        assert!(near(support[1], privacy[1]), "{name}: {support:?} beside {privacy:?}");
        if way.1 == WIDE {
            assert!(near(terms[1], privacy[1]) && near(right(second) + 16.0, terms[0]), "{name}: {terms:?} too");
        } else {
            // Too narrow for all three, the line breaks after a dot, never inside a link the page
            // keeps on one line.
            assert!(terms[1] >= privacy[1] + line, "{name}: {terms:?} on the line under {privacy:?}");
        }
    }
}

#[test]
fn a_sign_in_codes_pictures_that_cant_show_keep_their_words_inside_their_frames() {
    for way in WAYS {
        let r = read(SIGN_IN, way);
        let name = named(way);
        let stand_ins: Vec<(&ElementInfo, &ElementInfo)> =
            r.within().into_iter().filter_map(|words| Some((words, r.stand_in(words)?))).collect();
        let alts: Vec<&str> = stand_ins.iter().filter_map(|(words, _)| words.text.as_deref()).collect();
        assert_eq!(alts, ["One", "Two"], "{name}: the social links, while pictures from the web wait");

        // Side by side in the middle of the sheet, no further apart than the 24 points their page
        // set between them: the columns it left empty either side share what they leave.
        let [(_, one), (_, two)] = stand_ins[..] else { panic!("{name}: two of them") };
        let between = two.rect[0] - right(one.rect);
        assert!(between > 0.0 && between <= 24.0 + 0.5, "{name}: {between} between {:?} and {:?}", one.rect, two.rect);
        let sheet = r.box_of("#f0f0f0");
        assert!(near((one.rect[0] + right(two.rect)) / 2.0, middle(sheet)), "{name}: in the middle of {sheet:?}");
        for (words, frame) in stand_ins {
            let [wide, _] = words.text_size.expect("laid out");
            assert!(wide <= words.rect[2] + 0.5, "{name}: {:?} {wide} wide in {:?}", words.text, words.rect);
            assert!(holds(frame.rect, words.rect), "{name}: {:?} in {:?}", words.rect, frame.rect);
            // Cut short, the whole of them shows on hover.
            let help = words.text_cut.then(|| words.text.clone()).flatten();
            assert_eq!(words.help, help, "{name}: {:?}", words.text);
        }
    }
}

#[test]
fn a_sign_in_codes_legal_links_copy_as_written_and_open_between_their_dots() {
    let mut r = read(SIGN_IN, (Appearance::Light, WIDE));
    let clipboard = rune::clipboard::memory();
    r.rt.use_clipboard(&clipboard);

    // Drawn in capitals, the words copy as the page wrote them, and the dots as nothing.
    let first = r.scroll_to(LEGAL[0]);
    let last = r.now(LEGAL[2]);
    let y = first[1] + first[3] / 2.0;
    r.drag((first[0] - 2.0, y), (right(last) + 2.0, y));
    r.copy();
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(LEGAL.join("\t").as_str()));

    let support = r.scroll_to("Support");
    let (x, y) = (middle(support), support[1] + support[3] / 2.0);
    r.rt.pointer_move(x, y);
    r.rt.pointer_down(x, y);
    r.rt.pointer_up(x, y);
    r.rt.frame(1.0 / 60.0);
    assert_eq!(r.rt.take_url_requests(), ["https://orchard.example/support"]);
}

/// What the alert says happened, and the account it happened to, under that.
const GIVEN: &str = "Seed Ledger was given access to your Orchard account";
const ACCOUNT: &str = "malee@orchard.example";

#[test]
fn an_account_alert_is_as_wide_as_its_page_lets_it_be_with_what_it_says_inside_its_card() {
    for way in WAYS.into_iter().chain([(Appearance::Light, ROOMY)]) {
        let r = read(ALERT, way);
        let way = named(way);
        r.keeps_to_the_body(&way);
        assert_eq!(r.body().fill, r.page(Scheme::Light).c.page, "{way}: made for a white page");

        // Its card, framed, on a table its page gave no width and kept to 516 points: as wide as
        // that or as the room lets it be, but for a gutter of 8 either side, in the middle.
        let card = r.within().into_iter().find(|e| e.border_color.is_some_and(|c| c.hex() == "#d5dbd6ff"));
        let card = card.expect("a framed card").rect;
        let (body, [inside, _, inside_right, _]) = (r.body().rect, r.body().inset);
        let room = body[2] - inside - inside_right;
        assert!(near(card[2], room.min(516.0) - 2.0 * 8.0), "{way}: {card:?} between gutters, in a room of {room}");
        assert!(near(middle(card), middle(body)), "{way}: {card:?} in the middle of {body:?}");

        // What happened, across the inside of the card, on no more lines than it needs there.
        let given = r.text(GIVEN);
        assert!(near(given.rect[2], card[2] - 2.0 * 21.0), "{way}: {:?} across the inside of {card:?}", given.rect);
        assert!(lines(given) <= 3, "{way}: on three lines at most: {:?}", given.text);

        // The account under it, on a table as wide as what it holds: on one line no wider than
        // its words, by the middle of the card.
        let account = r.text(ACCOUNT);
        let [written, _] = account.text_size.expect("laid out");
        assert!(holds(card, account.rect) && lines(account) == 1, "{way}: {:?} on one line in {card:?}", account.rect);
        assert!(near(account.rect[2], written), "{way}: {:?} as wide as its words, {written}", account.rect);
        let off = centre(r.spread(ACCOUNT)) - middle(card);
        assert!(off.abs() < 16.0, "{way}: by the middle of the card, the room of its picture beside it: {off}");

        // Its button: white words on a round box as wide as they need, in the middle.
        let button = r.filled("#1b6e4a");
        let button = *button.first().unwrap_or_else(|| panic!("{way}: its button"));
        let label = r.text("Check activity").rect;
        assert!(near(button.rect[3], 40.0) && button.radius >= 19.5, "{way}: round: {:?}", button.rect);
        assert!(near(button.rect[2], label[2] + 2.0 * 24.0), "{way}: {:?} round {label:?}", button.rect);
        assert!(near(middle(button.rect), middle(card)), "{way}: {:?} in the middle of {card:?}", button.rect);
        assert!(near(centre(r.spread("Check activity")), middle(button.rect)), "{way}: its words in its middle");
        assert!(r.inked("Check activity", "#ffffff"), "{way}: white on it, not {}", r.ink("Check activity"));

        // The address it gives for the same, whole inside the card.
        let address = r.link("https://orchard.example/account/notifications");
        assert!(holds(card, address), "{way}: {address:?} inside {card:?}");

        // The note over the card, as wide as it: its words have all its picture and the 13 points
        // after that leave of it.
        let note = r.box_of("#eef3ef");
        assert!(near(note[0], card[0]) && near(note[2], card[2]), "{way}: {note:?} over {card:?}");
        let copy = r.within().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("This is a copy")));
        let copy = copy.expect("its note").rect;
        assert!(holds(note, copy) && near(right(copy), right(note) - 16.0), "{way}: {copy:?} to the end of {note:?}");
        assert!(copy[2] >= note[2] - 2.0 * 16.0 - 13.0 - 20.0 - 0.5, "{way}: {copy:?} in what a picture leaves");
    }
}

#[test]
fn an_account_alerts_words_show_selected_where_they_are_dragged_across_and_copy() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let mut r = read(ALERT, (appearance, WIDE));
        let clipboard = rune::clipboard::memory();
        r.rt.use_clipboard(&clipboard);
        let page = r.ground(ACCOUNT);

        // Dragged from where it starts to the end of the account under it, both are selected and
        // copy, a paragraph each.
        let given = r.scroll_to(GIVEN);
        let account = r.now(ACCOUNT);
        r.drag((given[0] + 1.0, given[1] + 4.0), (right(account) - 1.0, account[1] + account[3] / 2.0));
        let both = format!("{GIVEN}\n\n{ACCOUNT}");
        assert_eq!(r.rt.selected_text().as_deref(), Some(both.as_str()), "{appearance:?}");
        r.copy();
        assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(both.as_str()), "{appearance:?}");

        // What is selected shows on the page it is on, white in either window: under the account
        // is the selection colour of the light page, over its white.
        r.look_again();
        let (under, selection) = (r.ground(ACCOUNT), over(r.page(Scheme::Light).selection(), page));
        assert!(apart(under, selection) <= 6, "{appearance:?}: {under:?} under what is selected, not {selection:?}");
        assert!(apart(under, page) > 24, "{appearance:?}: {under:?} shows on {page:?}");
    }
}

/// The job alert's greeting: a link set as a box, in a heading its page sets in running weight.
const GREETING: &str = "Hi Mira,Seed Ledger is hiring for a Platform Intern role.";
/// The links at the foot of the job alert, each set as a box, with the dots between them.
const FOOT: &str = "Manage job alerts \u{a0}·\u{a0} Unsubscribe \u{a0}·\u{a0} Help";

#[test]
fn a_job_alerts_links_set_as_boxes_keep_to_its_card_and_its_foot_to_one_line() {
    for way in WAYS {
        let r = read(JOB_ALERT, way);
        let way = named(way);
        r.keeps_to_the_body(&way);
        let card = r.box_of("#ffffff");

        // The greeting in the card, in running weight but for the names in it.
        let greeting = r.text(GREETING);
        let weight = greeting.text_style.as_ref().expect("a text").weight;
        assert!(holds(card, greeting.rect), "{way}: {:?} in {card:?}", greeting.rect);
        assert!(weight < ore_ui::prose::BOLD, "{way}: the greeting in the page's weight, not {weight}");

        // The job's link, in a cell of a table a link is set round, in the card under the greeting.
        let job = r.link("https://jobs.orchard.example/view/4102");
        assert!(holds(card, job) && job[1] > greeting.rect[1], "{way}: {job:?} in {card:?}, after the greeting");

        // Both buttons in the card, the words of the first on one line inside its round box.
        let button = r.box_of("#0a66c2");
        let label = r.text("View jobs");
        assert!(holds(card, button), "{way}: {button:?} in {card:?}");
        assert!(holds(button, label.rect) && lines(label) == 1, "{way}: {:?} in {button:?}", label.rect);
        let other = r.text("Manage alerts").rect;
        assert!(holds(card, other), "{way}: {other:?} in {card:?}");

        // The links at its foot, after the card, on one line with the dots between them.
        let foot = r.text(FOOT);
        assert!(foot.rect[1] >= bottom(card) && lines(foot) == 1, "{way}: {:?}", foot.rect);
    }
}

#[test]
fn a_job_alerts_promo_is_as_wide_as_its_card_with_its_words_set_left_beside_its_pictures_half() {
    for way in WAYS {
        let r = read(JOB_ALERT, way);
        let way = named(way);
        let (card, promo) = (r.box_of("#ffffff"), r.box_of("#eef3f8"));

        // As wide as the card: its picture's half asks for more room than its words alone.
        assert!(near(promo[0], card[0]) && near(promo[2], card[2]), "{way}: {promo:?} across {card:?}");

        // Its words where their page set them, at the left of their half, though the cell they
        // are in is aligned right.
        let install = r.text("Install widgets").rect;
        let [left, _] = r.spread("Install widgets");
        assert!(near(install[0], promo[0] + 24.0), "{way}: {install:?} 24 points into {promo:?}");
        assert!(left - install[0] < 2.0, "{way}: drawn from {left}, at the left of {install:?}");

        // The picture's column, the right half of it.
        let picture = r.text("Feed widget").rect;
        assert!(picture[0] >= middle(promo) - 0.5 && holds(promo, picture), "{way}: {picture:?} in {promo:?}");
    }
}

/// The bottom edge of `rect`.
fn bottom([_, y, _, height]: [f32; 4]) -> f32 {
    y + height
}

#[test]
fn a_page_answered_or_passed_on_says_every_word_the_reader_draws_of_it() {
    let words = |html: &str| plain(&from_html(html).blocks).split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    for page in [REPORT, OUTLOOK, NEWSLETTER, THAI_INVOICE, BANNER, SIGN_IN, ALERT, JOB_ALERT] {
        let enclosed = enclosable(page, &HashSet::new()).expect("a page read whole");
        assert_eq!(words(&enclosed), words(page));
    }
}
