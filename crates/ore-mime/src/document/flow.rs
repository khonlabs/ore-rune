//! The paragraph being written: text appended a piece at a time as a page lays it out, with the
//! style each piece is set in, the link it is part of, the pictures standing among its words and
//! the runs its page keeps on one line.

use std::ops::Range;

use ore_core::document::{
    Atom, Frame, Href, Image, LineHeight, LinkSpan, Style, Styled, Text, TextBox, TextPicture, TextSize, web_addresses,
};

/// What sets how tall a line of text is: its size and line height.
type Metrics = (Option<TextSize>, Option<LineHeight>);

fn metrics(style: Style) -> Metrics {
    (style.size, style.line)
}

/// What a paragraph comes to once written: see [`Flow::take`].
#[derive(Debug, PartialEq)]
pub(crate) enum Written {
    /// Words, and the pictures and inline boxes standing among them.
    Text(Text),
    /// A line that shows nothing but is held open, as a paragraph of a no-break space is: as tall
    /// as its text.
    Blank(Text),
    /// Pictures and inline boxes on a line of their own, with no words beside them.
    Atoms(Vec<Atom>),
}

#[derive(Clone, Copy, Debug)]
enum AtomKind {
    Picture(usize),
    Box(usize),
}

/// A paragraph in progress.
#[derive(Debug, Default)]
pub(crate) struct Flow {
    content: String,
    styles: Vec<Styled>,
    links: Vec<LinkSpan>,
    /// The pictures set among the words, by where they stand.
    pictures: Vec<TextPicture>,
    /// Inline boxes (`display: inline-block`) set among the words, by where they stand.
    boxes: Vec<TextBox>,
    /// Arrival order of pictures and inline boxes when no words stand beside them.
    atom_order: Vec<AtomKind>,
    /// Where the run in `style` started.
    run_start: usize,
    style: Style,
    /// The link open now, and where in this paragraph it started.
    link: Option<(usize, Href)>,
    /// The runs kept on one line, by where they start.
    unbroken: Vec<Range<usize>>,
    /// Where the run kept on one line open now started.
    unbroken_from: Option<usize>,
    /// Whitespace met since the last text: one space before the next text on the line.
    space_before: bool,
    /// Whether anything written shows: see [`Flow::has_text`].
    shows: bool,
    /// Whether anything written holds a line open, showing or not: a no-break space or padding
    /// that takes no room does, as collapsed whitespace doesn't.
    holds_line: bool,
    /// The metrics of the text that starts the last line that shows anything.
    line_metrics: Option<Metrics>,
}

impl Flow {
    /// Appends `text` in `style`. Whitespace shows as one space between words and none at the start
    /// of a line, unless `keeps_whitespace`; a line break written as CR LF or CR is one `\n` either
    /// way.
    pub fn push(&mut self, text: &str, style: Style, keeps_whitespace: bool) {
        self.restyle(style);
        let visible = text.chars().any(shows);
        if visible && (self.at_line_start() || self.line_metrics.is_none()) {
            self.line_metrics = Some(metrics(style));
        }
        self.shows |= visible;
        self.holds_line |= text.chars().any(|c| !is_collapsible(c) || keeps_whitespace && matches!(c, ' ' | '\t'));
        if keeps_whitespace {
            let mut chars = text.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '\r' if chars.peek() == Some(&'\n') => {}
                    '\r' => self.content.push('\n'),
                    c => self.content.push(c),
                }
            }
            self.space_before = false;
            return;
        }
        for (index, word) in text.split(is_collapsible).enumerate() {
            // Whitespace before every word but the first.
            self.space_before |= index > 0;
            if word.is_empty() {
                continue;
            }
            if self.space_before && !self.at_line_start() {
                self.push_space();
            }
            self.content.push_str(word);
            self.space_before = false;
        }
    }

    /// The space between two words. It belongs to neither a run nor a link that starts at it: a
    /// space before a link is not underlined with it.
    fn push_space(&mut self) {
        let at = self.content.len();
        self.content.push(' ');
        if self.run_start == at {
            self.run_start += 1;
        }
        // Nor to a run kept on one line: the line may still break before it.
        if self.unbroken_from == Some(at) {
            self.unbroken_from = Some(at + 1);
        }
        if let Some((start, _)) = &mut self.link
            && *start == at
        {
            *start += 1;
        }
    }

    /// `<br>`: every one starts a new line.
    pub fn line_break(&mut self) {
        self.content.push('\n');
        self.space_before = false;
        // A line break holds its line open, as in a browser: `<p><br></p>` is a blank line.
        self.holds_line = true;
    }

    /// The edge of a block that sits on lines of its own (`div`): the text before it ends its line,
    /// once.
    pub fn end_line(&mut self) {
        if !self.at_line_start() {
            self.content.push('\n');
        }
        self.space_before = false;
    }

    /// Starts a link to `href` here, ending any link open now.
    pub fn open_link(&mut self, href: Href) {
        self.close_link();
        self.link = Some((self.content.len(), href));
    }

    pub fn close_link(&mut self) {
        if let Some((start, href)) = self.link.take() {
            self.links.push(LinkSpan { range: start..self.content.len(), href });
        }
    }

    /// Starts a run its lines may not break inside here (`white-space: nowrap`), ending any open
    /// now.
    pub fn open_unbroken(&mut self) {
        self.close_unbroken();
        self.unbroken_from = Some(self.content.len());
    }

    pub fn close_unbroken(&mut self) {
        if let Some(start) = self.unbroken_from.take() {
            self.unbroken.push(start..self.content.len());
        }
    }

    /// The link open now: where a picture inside it goes.
    pub fn link(&self) -> Option<&Href> {
        self.link.as_ref().map(|(_, href)| href)
    }

    /// Sets `image` here, among the words of the line, as a page sets a picture in a line of text:
    /// a space before it shows, and the line goes on after it.
    pub fn picture(&mut self, image: Image) {
        if self.space_before && !self.at_line_start() {
            self.push_space();
        }
        self.space_before = false;
        self.atom_order.push(AtomKind::Picture(self.pictures.len()));
        self.pictures.push(TextPicture { at: self.content.len(), image });
    }

    /// Sets `frame` here, among the words of the line, as an inline badge or pill:
    /// a space before it shows, and the line goes on after it.
    pub fn inline_box(&mut self, frame: Frame) {
        if self.space_before && !self.at_line_start() {
            self.push_space();
        }
        self.space_before = false;
        self.atom_order.push(AtomKind::Box(self.boxes.len()));
        self.boxes.push(TextBox { at: self.content.len(), frame });
    }

    /// Whether anything shows yet: text other than whitespace and characters that take no room.
    pub fn has_text(&self) -> bool {
        self.shows
    }

    /// Whether all that is written is pictures and/or inline boxes, with no words beside them.
    pub fn has_only_atoms(&self) -> bool {
        !self.shows && (!self.pictures.is_empty() || !self.boxes.is_empty())
    }

    /// Whether nothing is on the line being written yet: no word and no picture.
    pub fn starts_line(&self) -> bool {
        self.at_line_start()
    }

    /// Whether `text` in `style` would start the line now in other metrics than the line before
    /// it. Each line of a page is as tall as its own text, which the lines of one paragraph can't
    /// be, so such a line starts a paragraph of its own: see [`Flow::take_before_line`].
    pub fn changes_metrics(&self, text: &str, style: Style) -> bool {
        self.shows
            && self.at_line_start()
            && text.chars().any(shows)
            && self.line_metrics.is_some_and(|line| line != metrics(style))
    }

    /// The paragraph before a line in other metrics, as [`Flow::take`] gives it, but with the
    /// blank lines that end it kept, as lines of a no-break space in the style before them.
    pub fn take_before_line(&mut self) -> Option<Written> {
        let breaks = self.content.len() - self.content.trim_end_matches('\n').len();
        if breaks > 1 {
            self.content.truncate(self.content.len() - breaks);
            (1..breaks).for_each(|_| self.content.push_str("\n\u{a0}"));
        }
        self.take()
    }

    /// The paragraph written so far, without blank lines at either end or whitespace after it, its
    /// web addresses made links and its pictures where they stand. Pictures with no words beside
    /// them are a line of pictures; else when nothing in it shows but something holds a line open,
    /// as a paragraph of a no-break space does, it is that blank line, as tall as its text; `None`
    /// when it holds nothing. A link, style or run kept on one line open now carries on into the
    /// next paragraph.
    pub fn take(&mut self) -> Option<Written> {
        let style = self.style;
        self.restyle(Style::default());
        let link = self.link.as_ref().map(|(_, href)| href.clone());
        self.close_link();
        let unbroken_open = self.unbroken_from.is_some();
        self.close_unbroken();
        let content = std::mem::take(&mut self.content);
        let styles = std::mem::take(&mut self.styles);
        let links = std::mem::take(&mut self.links);
        let pictures = std::mem::take(&mut self.pictures);
        let boxes = std::mem::take(&mut self.boxes);
        let atom_order = std::mem::take(&mut self.atom_order);
        let unbroken = std::mem::take(&mut self.unbroken);
        self.run_start = 0;
        self.space_before = false;
        self.style = style;
        self.link = link.map(|href| (0, href));
        self.unbroken_from = unbroken_open.then_some(0);
        let holds_line = std::mem::take(&mut self.holds_line);
        self.line_metrics = None;
        if !std::mem::take(&mut self.shows) {
            if !atom_order.is_empty() {
                let mut pic_opts: Vec<Option<Image>> = pictures.into_iter().map(|p| Some(p.image)).collect();
                let mut box_opts: Vec<Option<Frame>> = boxes.into_iter().map(|b| Some(b.frame)).collect();
                let atoms = atom_order
                    .into_iter()
                    .filter_map(|kind| match kind {
                        AtomKind::Picture(i) => pic_opts.get_mut(i).and_then(Option::take).map(Atom::Image),
                        AtomKind::Box(i) => box_opts.get_mut(i).and_then(Option::take).map(Atom::Frame),
                    })
                    .collect();
                return Some(Written::Atoms(atoms));
            }
            return holds_line.then(|| Written::Blank(blank_line(&content, &styles)));
        }

        // Blank lines go from the start, the first line's indent stays; whitespace that shows as
        // nothing goes from the end, but for the blank lines held there, as a line of a no-break
        // space stays. A picture or inline box
        // keeps its place on its line.
        let leading = content.len() - content.trim_start().len();
        let start = content[..leading].rfind('\n').map_or(0, |line_break| line_break + 1);
        let start = pictures.first().map_or(start, |picture| start.min(picture.at));
        let start = boxes.first().map_or(start, |b| start.min(b.at));
        let end = content.trim_end_matches(is_collapsible).len();
        let end = pictures.last().map_or(end, |picture| end.max(picture.at));
        let end = boxes.last().map_or(end, |b| end.max(b.at));
        let shift = |range: Range<usize>| range.start.clamp(start, end) - start..range.end.clamp(start, end) - start;
        let mut trimmed = content[start..end].to_owned();
        // The last line break ends the last line; each one after it holds a blank line, as
        // `<div><br></div>` after a line does in a browser.
        let blank_lines = content[end..].matches('\n').count().saturating_sub(1);
        trimmed.push_str(&"\n\u{a0}".repeat(blank_lines));
        let styles = styles.into_iter().map(|styled| Styled { range: shift(styled.range), ..styled }).collect();
        let mut links: Vec<LinkSpan> = links
            .into_iter()
            .map(|link| LinkSpan { range: shift(link.range), ..link })
            .filter(|l| !l.range.is_empty())
            .collect();
        links.extend(text_links(&trimmed, &links));
        let pictures =
            pictures.into_iter().map(|picture| TextPicture { at: picture.at.clamp(start, end) - start, ..picture });
        let boxes = boxes.into_iter().map(|b| TextBox { at: b.at.clamp(start, end) - start, ..b });
        let unbroken = unbroken.into_iter().map(shift).collect();
        let text = Text::new(trimmed, styles, links)
            .with_pictures(pictures.collect())
            .with_boxes(boxes.collect())
            .with_unbroken(unbroken);
        Some(Written::Text(text))
    }

    /// Whether nothing is on the line being written yet: it is the first, or follows a line break,
    /// and no picture or inline box stands on it.
    fn at_line_start(&self) -> bool {
        let line_start = self.content.is_empty() || self.content.ends_with('\n');
        line_start
            && self.pictures.last().is_none_or(|picture| picture.at < self.content.len())
            && self.boxes.last().is_none_or(|b| b.at < self.content.len())
    }

    /// Ends the run in the current style when `style` differs from it.
    fn restyle(&mut self, style: Style) {
        if style == self.style {
            return;
        }
        if self.content.len() > self.run_start {
            self.styles.push(Styled { range: self.run_start..self.content.len(), style: self.style });
        }
        self.run_start = self.content.len();
        self.style = style;
    }
}

/// A line that shows nothing, as tall as the text of `styles` that holds it open in `content`.
fn blank_line(content: &str, styles: &[Styled]) -> Text {
    let holder = content.find(|c| !is_collapsible(c)).unwrap_or(0);
    let held =
        styles.iter().find(|styled| styled.range.contains(&holder)).map_or_else(Style::default, |styled| styled.style);
    let style = Style { size: held.size, line: held.line, ..Style::default() };
    let line = "\u{a0}";
    Text::new(line.to_owned(), vec![Styled { range: 0..line.len(), style }], Vec::new())
}

/// The web addresses written as text in `content`, outside its `links`, as links to themselves.
fn text_links(content: &str, links: &[LinkSpan]) -> Vec<LinkSpan> {
    let mut existing = links.iter().map(|link| link.range.clone()).collect::<Vec<_>>();
    existing.sort_by_key(|range| range.start);
    let mut next = existing.iter().peekable();
    web_addresses(content)
        .filter(|range| {
            while next.peek().is_some_and(|link| link.end <= range.start) {
                next.next();
            }
            next.peek().is_none_or(|link| link.start >= range.end)
        })
        .filter_map(|range| Some(LinkSpan { href: Href::parse(&content[range.clone()])?, range }))
        .collect()
}

/// Whether `c` shows: neither whitespace nor a character that takes no room.
fn shows(c: char) -> bool {
    !c.is_whitespace() && !is_invisible(c)
}

/// Whitespace a page shows as one space: HTML's ASCII whitespace. A no-break space is not.
fn is_collapsible(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{C}')
}

/// Characters that take no room, which newsletters repeat to pad a preview line: zero-width
/// spaces and joiners, the combining grapheme joiner, the soft hyphen, the word joiner and the
/// byte order mark.
pub(crate) fn is_invisible(c: char) -> bool {
    matches!(c, '\u{AD}' | '\u{34F}' | '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}')
}

#[cfg(test)]
mod tests;
