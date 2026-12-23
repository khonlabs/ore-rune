//! An event's notes as a person reads them. Calendars keep notes as plain text or as a little
//! HTML: Google Calendar's editor writes line breaks, paragraphs, lists, bold, italics, underline
//! and links. Whoever wrote the event chose every word, so the notes are read into a [`Text`],
//! which holds styles and web, mail and phone links and nothing else: any other markup is read for
//! its words alone.
//!
//! A line break written into notes in HTML still breaks the line, as Google Calendar shows it;
//! other runs of spaces are one space, as in a browser. Text in angle brackets that is no tag
//! stays as written, and web addresses and phone numbers written out become links. One pass over
//! the notes, however they are crafted. An editor changes their words as [`Notes`].

use std::ops::Range;

use ore_core::document::{Href, LinkSpan, Style, Styled, Text, Weight, phone_numbers, web_addresses};

mod edited;
mod markup;

pub use edited::Notes;
use markup::{Piece, Pieces, Tag};

/// `notes` as a person reads them: their words laid out in lines, with their styles and links.
pub fn read(notes: &str) -> Text {
    let Read { words, styles, mut links } = lay_out(notes);
    let written_out = written_out(&words, &links);
    links.extend(written_out);
    Text::new(words, styles, links)
}

/// `words` as they stand, the web addresses and phone numbers written out in them links: an event's
/// place, which calendars keep as plain text.
pub fn linked(words: &str) -> Text {
    Text::new(words.to_owned(), Vec::new(), written_out(words, &[]))
}

/// The words of `notes` alone, laid out as [`read`] lays them out: what a search looks through.
pub fn words(notes: &str) -> String {
    lay_out(notes).words
}

/// Notes laid out, before the addresses written out in them are found.
#[derive(Default)]
struct Read {
    words: String,
    styles: Vec<Styled>,
    /// The notes' own links, in order and apart.
    links: Vec<LinkSpan>,
}

fn lay_out(notes: &str) -> Read {
    let notes = notes.trim();
    if !markup::has_markup(notes) {
        let words = markup::decode(notes).replace("\r\n", "\n").replace('\r', "\n");
        return Read { words, ..Read::default() };
    }
    let mut reader = Reader::default();
    for piece in Pieces::new(notes) {
        match piece {
            Piece::Words(words) => reader.words(&markup::decode(words)),
            Piece::Tag(tag) => reader.tag(&tag),
            Piece::Aside => {}
        }
    }
    reader.close_link();
    reader.read
}

/// Links for the web addresses and phone numbers written out in `words` outside the notes' own
/// `links`, in order. A number inside an address is the address's: the [`Text`] they make keeps the
/// link that starts first.
fn written_out(words: &str, links: &[LinkSpan]) -> Vec<LinkSpan> {
    let addresses = web_addresses(words).filter_map(|range| Some((Href::parse(&words[range.clone()])?, range)));
    let numbers = phone_numbers(words).filter_map(|range| Some((Href::phone(&words[range.clone()])?, range)));
    let mut found: Vec<LinkSpan> = addresses.chain(numbers).map(|(href, range)| LinkSpan { href, range }).collect();
    found.sort_by_key(|link| link.range.start);
    let mut links = links.iter().peekable();
    found.retain(|found| {
        while links.next_if(|link| link.range.end <= found.range.start).is_some() {}
        links.peek().is_none_or(|link| link.range.start >= found.range.end)
    });
    found
}

/// Lays notes in HTML out as their tags and words come.
#[derive(Default)]
struct Reader {
    read: Read,
    owed: Owed,
    open: Open,
    link: Option<OpenLink>,
    /// The lists the words are in, the innermost last.
    lists: Vec<List>,
}

/// What is owed before the next words: held back so that notes neither start nor end with it, and
/// a block inside a block breaks the line once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Owed {
    #[default]
    Nothing,
    /// A space, in the style of the spaces that owe it.
    Space(Style),
    /// Line breaks: two leave a blank line.
    Breaks(usize),
}

/// How many of each styling element the words are in.
#[derive(Default)]
struct Open {
    bold: u32,
    italic: u32,
    underline: u32,
    strike: u32,
    code: u32,
}

impl Open {
    fn style(&self) -> Style {
        Style {
            weight: if self.bold > 0 { Weight::BOLD } else { Weight::NORMAL },
            italic: self.italic > 0,
            underline: self.underline > 0,
            strike: self.strike > 0,
            code: self.code > 0,
            ..Style::default()
        }
    }

    /// The count element `name` styles by, if it styles.
    fn count(&mut self, name: &str) -> Option<&mut u32> {
        Some(match name {
            "b" | "strong" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => &mut self.bold,
            "i" | "em" | "cite" | "var" => &mut self.italic,
            "u" | "ins" => &mut self.underline,
            "s" | "strike" | "del" => &mut self.strike,
            "code" | "kbd" | "samp" | "tt" => &mut self.code,
            _ => return None,
        })
    }
}

/// A link the words are in, and the words it holds so far.
struct OpenLink {
    href: Href,
    words: Option<Range<usize>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    Bullets,
    /// Numbered, the next item `next`.
    Numbers {
        next: u32,
    },
}

/// Elements that set their words apart as a paragraph, a blank line before and after.
const PARAGRAPHS: &[&str] =
    &["p", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "pre", "table", "hr", "dl", "figure"];

/// How many lists in a list item is set in at most.
const DEEPEST_LIST: usize = 8;

/// Elements that start their words on a line of their own.
const LINES: &[&str] = &[
    "div",
    "ul",
    "ol",
    "li",
    "tr",
    "dt",
    "dd",
    "section",
    "article",
    "header",
    "footer",
    "nav",
    "aside",
    "main",
    "address",
    "center",
    "details",
    "summary",
    "figcaption",
    "caption",
    "form",
    "fieldset",
];

/// The whitespace HTML runs together.
fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c')
}

impl Reader {
    fn tag(&mut self, tag: &Tag<'_>) {
        let name = tag.name.as_str();
        if let Some(count) = self.open.count(name) {
            *count = if tag.closing { count.saturating_sub(1) } else { *count + 1 };
        }
        if PARAGRAPHS.contains(&name) {
            self.owe(Owed::Breaks(2));
        } else if LINES.contains(&name) {
            self.owe(Owed::Breaks(1));
        }
        match (name, tag.closing) {
            ("br", _) => self.break_line(),
            ("td" | "th", _) => self.owe(Owed::Space(Style::default())),
            ("a", _) => {
                self.close_link();
                self.link = (!tag.closing)
                    .then(|| tag.attribute("href").and_then(|href| Href::parse(&href)))
                    .flatten()
                    .map(|href| OpenLink { href, words: None });
            }
            ("ul", false) => self.lists.push(List::Bullets),
            ("ol", false) => {
                let start = tag.attribute("start").and_then(|start| start.trim().parse().ok()).unwrap_or(1);
                self.lists.push(List::Numbers { next: start });
            }
            ("ul" | "ol", true) => {
                self.lists.pop();
            }
            ("li", false) => self.item(),
            _ => {}
        }
    }

    /// Starts a list item with its bullet or number, set in from the items of the lists around it,
    /// as far as [`DEEPEST_LIST`] lists in: deeper is past reading, or written to harm.
    fn item(&mut self) {
        let depth = self.lists.len().saturating_sub(1).min(DEEPEST_LIST);
        let marker = match self.lists.last_mut() {
            Some(List::Numbers { next }) => {
                let marker = format!("{next}. ");
                *next = next.saturating_add(1);
                marker
            }
            Some(List::Bullets) | None => "• ".to_owned(),
        };
        self.push(&format!("{}{marker}", "    ".repeat(depth)), Style::default(), false);
    }

    /// Lays out `words` read from between tags: each run of spaces a space, or the line breaks it
    /// holds.
    fn words(&mut self, words: &str) {
        let mut rest = words;
        while !rest.is_empty() {
            let blank = rest.find(|c| !is_blank(c)).unwrap_or(rest.len());
            if blank > 0 {
                let breaks = rest[..blank].matches('\n').count();
                self.owe(if breaks > 0 { Owed::Breaks(breaks) } else { Owed::Space(self.open.style()) });
                rest = &rest[blank..];
            }
            let word = rest.find(is_blank).unwrap_or(rest.len());
            if word > 0 {
                self.push(&rest[..word], self.open.style(), true);
                rest = &rest[word..];
            }
        }
    }

    /// Owes `owed` before the next words, as well as what is owed already: a space owed to line
    /// breaks is dropped, and breaks owed together come to the most of them.
    fn owe(&mut self, owed: Owed) {
        self.owed = match (self.owed, owed) {
            (_, Owed::Nothing) | (Owed::Breaks(_) | Owed::Space(_), Owed::Space(_)) => self.owed,
            (Owed::Breaks(already), Owed::Breaks(more)) => Owed::Breaks(already.max(more)),
            (Owed::Nothing | Owed::Space(_), owed) => owed,
        };
    }

    /// A `<br>`: a line break more than is owed, so that two leave a blank line.
    fn break_line(&mut self) {
        self.owed = match self.owed {
            Owed::Breaks(already) => Owed::Breaks(already + 1),
            Owed::Nothing | Owed::Space(_) => Owed::Breaks(1),
        };
    }

    /// Lays `words` out after what is owed before them, in `style`, and in the open link when
    /// they are `linked`.
    fn push(&mut self, words: &str, style: Style, linked: bool) {
        if !self.read.words.is_empty() {
            match self.owed {
                Owed::Nothing => {}
                Owed::Space(style) => self.run(" ", style),
                Owed::Breaks(breaks) => self.run(&"\n".repeat(breaks), Style::default()),
            }
        }
        self.owed = Owed::Nothing;
        let start = self.read.words.len();
        self.run(words, style);
        let end = self.read.words.len();
        if let Some(link) = self.link.as_mut().filter(|_| linked) {
            link.words = Some(link.words.as_ref().map_or(start, |words| words.start)..end);
        }
    }

    /// Adds `words` in `style`, running on from the styled words before them when they match.
    fn run(&mut self, words: &str, style: Style) {
        let read = &mut self.read;
        let start = read.words.len();
        read.words.push_str(words);
        let range = start..read.words.len();
        if style.is_plain() {
            return;
        }
        match read.styles.last_mut() {
            Some(last) if last.style == style && last.range.end == start => last.range.end = range.end,
            _ => read.styles.push(Styled { range, style }),
        }
    }

    /// Ends the open link, keeping it if it held any words.
    fn close_link(&mut self) {
        if let Some(OpenLink { href, words: Some(range) }) = self.link.take() {
            self.read.links.push(LinkSpan { range, href });
        }
    }
}

#[cfg(test)]
mod tests;
