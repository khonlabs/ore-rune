//! How the person formatted what they wrote, as Gmail's formatting bar formats it: marks over
//! ranges of the text (bold, italic, underline, strikethrough, a link, a colour) and what each line
//! is (a paragraph, an item of a bulleted or numbered list, a line of a quote), and the pictures
//! set among the words. It lives beside the text and never inside it, so everything that reads the
//! text reads it as it was: the HTML a message goes with is drawn from both ([`ore_mime`'s
//! `formatted`]), and its plain text marks lists, quotes and links as plain text does
//! ([`Formatting::plain`]).

mod written_over;

use std::borrow::Cow;
use std::ops::Range;

/// The formatting of one text. The default formats nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Formatting {
    /// Marks over byte ranges of the text, none empty.
    pub marks: Vec<Marked>,
    /// What each `\n`-separated line is, the first first; lines past its end are paragraphs.
    pub lines: Vec<Line>,
}

/// A mark over a byte range of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marked {
    pub range: Range<usize>,
    pub mark: Mark,
}

/// How a run of text is marked.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    Bold,
    Italic,
    Underline,
    Strike,
    /// A link to this address.
    Link(String),
    /// Text in this colour, `#rrggbb`.
    Color(String),
    /// A picture shown in place of the text it marks, by its Content-ID among the draft's
    /// pictures ([`crate::Draft::pictures`]). The text it marks reads `[image: name]`, as Gmail
    /// writes a picture in plain text.
    Picture {
        id: String,
        /// How many points wide it shows, its height following; none for its own size. It is never
        /// wider than what it is read in.
        width: Option<u32>,
    },
}

/// What a line is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Line {
    #[default]
    Paragraph,
    /// An item of a bulleted list, nested this many levels in.
    Bullet(u8),
    /// An item of a numbered list, nested this many levels in.
    Numbered(u8),
    /// A line of a quote.
    Quote,
    /// The list item before it, going on after a line break: under its words, without a marker.
    Continued,
}

impl Formatting {
    /// Whether it formats nothing: the text goes as it reads.
    pub fn is_plain(&self) -> bool {
        self.marks.is_empty() && self.lines.iter().all(|line| *line == Line::Paragraph)
    }

    /// What line `index` is.
    pub fn line(&self, index: usize) -> Line {
        self.lines.get(index).copied().unwrap_or_default()
    }

    /// The marks over any of `range`.
    pub fn marks_over(&self, range: Range<usize>) -> impl Iterator<Item = &Marked> {
        self.marks.iter().filter(move |marked| marked.range.start < range.end && range.start < marked.range.end)
    }

    /// Follows `before`, the text it formats, having `range` of it replaced `with` other text:
    /// marks after it move with the text, marks across it keep what is left of them, and the
    /// lines it takes away go with it, those it brings being paragraphs.
    pub fn replace(&mut self, before: &str, range: Range<usize>, with: &str) {
        let (start, end) = (range.start.min(before.len()), range.end.min(before.len()).max(range.start));
        // What was marked of the run goes with it, and what comes in its place is marked by none.
        let shifted = |at: usize| at - (end - start) + with.len();
        let from = |at: usize| if at >= end { shifted(at) } else { at.min(start) };
        let to = |at: usize| if at > end { shifted(at) } else { at.min(start) };
        for marked in &mut self.marks {
            marked.range = from(marked.range.start)..to(marked.range.end);
        }
        self.marks.retain(|marked| !marked.range.is_empty());
        let first = before[..start].matches('\n').count();
        let gone = before[start..end].matches('\n').count();
        let come = with.matches('\n').count();
        if first < self.lines.len() {
            let to = (first + 1 + gone).min(self.lines.len());
            let kept = self.lines[first];
            self.lines.splice(first..to, std::iter::repeat_n(Line::Paragraph, 1 + come));
            self.lines[first] = kept;
        }
        self.tidy();
    }

    /// `text`, which it formats, as plain text marks what its lines are: an item of a list behind
    /// "* " or its number, two spaces in for each level it nests, and what goes on after a break in it
    /// under its words; a line of a quote behind "> ". Items are numbered as the composer and the
    /// HTML number them. Where a link leads follows its words, in angle brackets, unless they say so.
    pub fn plain(&self, text: &str) -> String {
        let text = &*self.with_addresses(text);
        if self.lines.iter().all(|line| *line == Line::Paragraph) {
            return text.to_owned();
        }
        // How far each level's list has counted, and how far in the words of the last item start.
        let mut numbers: Vec<usize> = Vec::new();
        let mut under = 0;
        let lines = text.split('\n').enumerate().map(|(index, words)| {
            let line = self.line(index);
            let marker = match line {
                Line::Bullet(level) | Line::Numbered(level) => {
                    let level = usize::from(level);
                    numbers.truncate(level + 1);
                    numbers.resize(level + 1, 0);
                    // A bullet starts another list, whose numbers would start over after it.
                    numbers[level] = if matches!(line, Line::Numbered(_)) { numbers[level] + 1 } else { 0 };
                    let mark = if numbers[level] > 0 { format!("{}.", numbers[level]) } else { "*".to_owned() };
                    let marker = format!("{}{mark} ", "  ".repeat(level));
                    under = marker.len();
                    marker
                }
                Line::Continued if words.is_empty() => String::new(),
                Line::Continued => " ".repeat(under),
                Line::Paragraph | Line::Quote => {
                    numbers.clear();
                    under = 0;
                    match line {
                        Line::Quote if words.is_empty() => ">".to_owned(),
                        Line::Quote => "> ".to_owned(),
                        _ => String::new(),
                    }
                }
            };
            format!("{marker}{words}")
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    /// `text` with the address of each link after its words, as `words <address>`: its lines are the
    /// lines they were.
    fn with_addresses<'t>(&self, text: &'t str) -> Cow<'t, str> {
        let mut out = String::new();
        let mut written = 0;
        for (range, address) in self.links() {
            let Some(words) = text.get(range.clone()).filter(|words| !leads_to(words, address)) else { continue };
            let end = range.start + words.trim_end().len();
            out.push_str(text.get(written..end).unwrap_or_default());
            out.push_str(" <");
            out.push_str(address.strip_prefix("mailto:").unwrap_or(address));
            out.push('>');
            written = end;
        }
        if written == 0 {
            return Cow::Borrowed(text);
        }
        out.push_str(&text[written..]);
        Cow::Owned(out)
    }

    /// The links of the text it formats, first to last: the words of each, which may be marked piece by
    /// piece, and where it leads.
    fn links(&self) -> Vec<(Range<usize>, &str)> {
        let mut pieces: Vec<(&Range<usize>, &str)> = Vec::new();
        for marked in &self.marks {
            if let Mark::Link(address) = &marked.mark {
                pieces.push((&marked.range, address));
            }
        }
        pieces.sort_by_key(|(range, _)| range.start);
        pieces
            .chunk_by(|(range, address), (next, to)| range.end == next.start && address == to)
            .map(|link| (link[0].0.start..link[link.len() - 1].0.end, link[0].1))
            .collect()
    }

    /// Without trailing paragraphs, which say nothing, so formatting that formats nothing is the
    /// default.
    fn tidy(&mut self) {
        while self.lines.last() == Some(&Line::Paragraph) {
            self.lines.pop();
        }
    }
}

/// Whether `words` say where a link to `address` leads, with or without its scheme.
fn leads_to(words: &str, address: &str) -> bool {
    let bare = |address: &str| {
        let address = address.trim();
        let at = ["https://", "http://", "mailto:"].iter().find_map(|scheme| address.strip_prefix(scheme));
        at.unwrap_or(address).trim_end_matches('/').to_owned()
    };
    words.trim().is_empty() || bare(words) == bare(address)
}

#[cfg(test)]
mod tests;
