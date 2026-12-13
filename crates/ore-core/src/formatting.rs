//! How the person formatted what they wrote, as Gmail's formatting bar formats it: marks over
//! ranges of the text (bold, italic, underline, strikethrough, a link, a colour) and what each line
//! is (a paragraph, an item of a bulleted or numbered list, a line of a quote), and the pictures
//! set among the words. It lives beside the
//! text and never inside it, so everything that reads the text reads it as it was: the HTML a
//! message goes with is drawn from both ([`ore_mime`'s `formatted`]), and its plain text marks
//! lists and quotes as plain text does ([`Formatting::plain`]).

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
    Picture(String),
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
    /// "* " or its number, two spaces in for each level it nests; a line of a quote behind "> ".
    pub fn plain(&self, text: &str) -> String {
        if self.lines.iter().all(|line| *line == Line::Paragraph) {
            return text.to_owned();
        }
        let mut numbers: Vec<usize> = Vec::new();
        let lines = text.split('\n').enumerate().map(|(index, words)| {
            let line = self.line(index);
            let level = match line {
                Line::Bullet(level) | Line::Numbered(level) => usize::from(level),
                Line::Paragraph | Line::Quote => {
                    numbers.clear();
                    0
                }
            };
            numbers.truncate(level + 1);
            numbers.resize(level + 1, 0);
            let indent = "  ".repeat(level);
            match line {
                Line::Paragraph => words.to_owned(),
                Line::Quote if words.is_empty() => ">".to_owned(),
                Line::Quote => format!("> {words}"),
                Line::Bullet(_) => format!("{indent}* {words}"),
                Line::Numbered(_) => {
                    numbers[level] += 1;
                    format!("{indent}{}. {words}", numbers[level])
                }
            }
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    /// Without trailing paragraphs, which say nothing, so formatting that formats nothing is the
    /// default.
    fn tidy(&mut self) {
        while self.lines.last() == Some(&Line::Paragraph) {
            self.lines.pop();
        }
    }
}

#[cfg(test)]
mod tests;
