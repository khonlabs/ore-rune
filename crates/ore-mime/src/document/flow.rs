//! The lines being written in one of a page's boxes: text appended a piece at a time as a page lays
//! it out, with the style each piece is set in, the link it is part of, the pictures and boxes
//! standing among its words, and the boxes and unbroken runs its page draws round stretches of it.
//!
//! Spaces collapse as CSS collapses them: one where they are written first, across every element
//! and past the end of none, and none where a line starts or ends. A line break ends its line: the
//! last one of a box starts no other.

use std::ops::Range;

use ore_core::document::{
    Atom, Block, Border, Heading, Href, Length, LinkSpan, Look, Margin, Stretch, Style, Styled, Text, TextAtom,
    TextBox, web_addresses,
};

use super::css::WhiteSpace;

/// The most inline boxes drawn inside one another: more than any line of mail needs, and a bound on
/// what every paragraph written inside them all repeats.
const MAX_BOXES: usize = 8;

/// What a line drawn with nothing on it is written as: as tall as its text, and nothing to see.
const BLANK: &str = "\u{a0}";

/// The block a run of lines makes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LinesKind {
    #[default]
    Paragraph,
    Heading(u8),
    Preformatted,
}

/// What lines of one paragraph share: how the box they fill is set. Lines set any other way are
/// another paragraph's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Setting {
    pub kind: LinesKind,
    pub base: Style,
    pub indent: Length,
}

/// A place among what is written: so many bytes in, after so many atoms.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Mark {
    byte: usize,
    atom: usize,
}

impl Mark {
    fn to(self, end: Self) -> Stretch {
        Stretch { bytes: self.byte.min(end.byte)..end.byte, atoms: self.atom..end.atom }
    }
}

/// An inline element's box, not closed yet.
#[derive(Clone, Debug)]
pub(crate) struct OpenBox {
    look: Look,
    /// How the element's own text is set.
    style: Style,
    from: Mark,
    /// Its place among the boxes opened here: those outside it opened before it.
    order: usize,
    /// Part of it is in a paragraph before: its first edge is drawn there.
    goes_on: bool,
}

/// A paragraph in progress.
#[derive(Debug, Default)]
pub(crate) struct Flow {
    setting: Setting,
    content: String,
    styles: Vec<Styled>,
    links: Vec<LinkSpan>,
    atoms: Vec<TextAtom>,
    /// The boxes closed, each with its place among those opened.
    boxes: Vec<(usize, TextBox)>,
    unbroken: Vec<Stretch>,
    /// The style of what is written now, and where the run in it started.
    style: Style,
    run_start: usize,
    /// The link open now, and where in this paragraph it started.
    link: Option<(usize, Href)>,
    /// Where the run kept on one line open now started.
    unbroken_from: Option<Mark>,
    open_boxes: Vec<OpenBox>,
    opened: usize,
    /// Something stands on the line being written, so spaces after it show.
    line_open: bool,
    /// The last of what stands on it is a space that another falls into.
    after_space: bool,
}

impl Flow {
    /// How the lines written now are set.
    pub fn setting(&self) -> Setting {
        self.setting
    }

    /// Sets the lines written from now on: before anything is written.
    pub fn set(&mut self, setting: Setting) {
        self.setting = setting;
    }

    /// Whether nothing is written yet that a paragraph would keep: a box with nothing in it is kept
    /// where its sides take room.
    pub fn is_empty(&self) -> bool {
        let takes_room = |look: &Look| {
            let sides = [(look.border.left, look.padding.left, look.margin.left)];
            let sides = sides.into_iter().chain([(look.border.right, look.padding.right, look.margin.right)]);
            sides.into_iter().any(|(border, padding, margin)| {
                !border.width.is_zero() || !padding.is_zero() || margin != Margin::NONE
            })
        };
        self.content.is_empty() && self.atoms.is_empty() && !self.boxes.iter().any(|(_, boxed)| takes_room(&boxed.look))
    }

    /// Whether anything stands on the line being written.
    pub fn is_line_open(&self) -> bool {
        self.line_open
    }

    /// Whether `text` written now with `white_space` would come to nothing: spaces between boxes.
    pub fn drops(&self, text: &str, white_space: WhiteSpace) -> bool {
        !self.line_open
            && !white_space.keeps_spaces()
            && text.chars().all(|c| is_collapsible(c) && !(white_space.keeps_lines() && matches!(c, '\n' | '\r')))
    }

    /// Appends `text` in `style`, its spaces and line ends as `white_space` has them. A line end
    /// written as CR LF or CR is one `\n`.
    pub fn push(&mut self, text: &str, style: Style, white_space: WhiteSpace) {
        self.restyle(style);
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            let c = match c {
                '\r' if chars.peek() == Some(&'\n') => continue,
                '\r' => '\n',
                c => c,
            };
            match c {
                '\n' if white_space.keeps_lines() => self.break_line(!white_space.keeps_spaces()),
                c if is_collapsible(c) && !white_space.keeps_spaces() => {
                    if self.line_open && !self.after_space {
                        self.content.push(' ');
                        self.after_space = true;
                    }
                }
                c => {
                    match c {
                        '\t' => self.content.push_str(tab(&self.content)),
                        c => self.content.push(c),
                    }
                    (self.line_open, self.after_space) = (true, false);
                }
            }
        }
    }

    /// `<br>`, set in `style`: every one ends its line, one with nothing on it included.
    pub fn line_break(&mut self, style: Style) {
        self.drop_space();
        self.restyle(style);
        self.break_line(false);
    }

    /// The edge of a block with no box of its own (`div`): the text before it ends its line, once.
    pub fn end_line(&mut self) {
        if self.line_open {
            self.break_line(true);
        }
    }

    fn break_line(&mut self, drops_space: bool) {
        if drops_space {
            self.drop_space();
        }
        self.content.push('\n');
        (self.line_open, self.after_space) = (false, false);
    }

    /// Sets `atom` here, among the words of the line. One out of the page's flow leaves the line as
    /// it is.
    pub fn atom(&mut self, atom: Atom) {
        if atom.look().flows() {
            (self.line_open, self.after_space) = (true, false);
        }
        self.atoms.push(TextAtom { at: self.content.len(), atom });
    }

    /// Whether what is written from here is part of a link, and to where.
    pub fn within_link(&mut self, link: Option<&Href>) {
        if let Some((start, href)) = self.link.take() {
            self.links.push(LinkSpan { range: start..self.content.len(), href });
        }
        self.link = link.map(|href| (self.content.len(), href.clone()));
    }

    /// Whether the lines written from here break only where written.
    pub fn keep_unbroken(&mut self, unbroken: bool) {
        if let Some(from) = self.unbroken_from.take() {
            self.unbroken.push(from.to(self.here()));
        }
        self.unbroken_from = unbroken.then(|| self.here());
    }

    /// Starts an inline element's box, drawn round what is written until it closes: whether there is
    /// room for it.
    pub fn open_box(&mut self, look: Look, style: Style) -> bool {
        if self.open_boxes.len() >= MAX_BOXES {
            return false;
        }
        let open = OpenBox { look, style, from: self.here(), order: self.opened, goes_on: false };
        self.opened += 1;
        self.open_boxes.push(open);
        true
    }

    pub fn close_box(&mut self) {
        if let Some(open) = self.open_boxes.pop() {
            self.draw(&open, true);
        }
    }

    /// Takes the inline boxes open here out of the way of a block written inside them, which they
    /// aren't drawn round: what to [`resume`](Self::resume) after it.
    pub fn suspend(&mut self) -> Vec<OpenBox> {
        let mut open = std::mem::take(&mut self.open_boxes);
        for open in &mut open {
            open.goes_on |= self.draw(open, false);
        }
        open
    }

    pub fn resume(&mut self, open: Vec<OpenBox>) {
        let from = self.here();
        self.opened = self.opened.max(open.last().map_or(0, |last| last.order + 1));
        self.open_boxes = open.into_iter().map(|open| OpenBox { from, ..open }).collect();
    }

    /// Adds the part of `open` that is written here, its last where it `closes`: whether there is
    /// any.
    fn draw(&mut self, open: &OpenBox, closes: bool) -> bool {
        let over = open.from.to(self.here());
        if over.is_empty() && !closes {
            return false;
        }
        let mut look = open.look.clone();
        if open.goes_on {
            (look.border.left, look.padding.left, look.margin.left) = (Border::default(), Length::ZERO, Margin::NONE);
        }
        if !closes {
            (look.border.right, look.padding.right, look.margin.right) =
                (Border::default(), Length::ZERO, Margin::NONE);
        }
        // Closed with nothing left in it, it draws at most the edges it has yet to.
        let draws = look.shows() && (!over.is_empty() || !open.goes_on);
        if draws || self.holds_other(open, &over) {
            self.boxes.push((open.order, TextBox { over, look, style: open.style }));
        }
        true
    }

    /// Whether anything but the element's own text is `over` in the box `open`, or nothing: only then
    /// does it say more of its lines than its text does.
    fn holds_other(&self, open: &OpenBox, over: &Stretch) -> bool {
        let from = over.bytes.start;
        let written = self.styles.iter().rev().take_while(|styled| styled.range.end > from);
        let written = written.map(|styled| &styled.style);
        let now = (self.content.len() > self.run_start.max(from)).then_some(&self.style);
        let is_other = |style: &Style| !stands_alike(style, &open.style);
        over.bytes.is_empty() || !over.atoms.is_empty() || now.into_iter().chain(written).any(is_other)
    }

    fn here(&self) -> Mark {
        Mark { byte: self.content.len(), atom: self.atoms.len() }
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

    /// Takes back the space a line would end in, with everything that ends or stands after it. What
    /// is written ends no earlier than what was before it, so each is looked at once a space.
    fn drop_space(&mut self) {
        if !std::mem::take(&mut self.after_space) {
            return;
        }
        self.content.pop();
        let end = self.content.len();
        shorten(self.styles.iter_mut().rev().map(|styled| &mut styled.range), end);
        shorten(self.links.iter_mut().rev().map(|link| &mut link.range), end);
        shorten(self.boxes.iter_mut().rev().map(|(_, boxed)| &mut boxed.over.bytes), end);
        shorten(self.unbroken.iter_mut().rev().map(|run| &mut run.bytes), end);
        self.atoms.iter_mut().rev().take_while(|atom| atom.at > end).for_each(|atom| atom.at = end);
        self.run_start = self.run_start.min(end);
        let marks = self.unbroken_from.iter_mut().chain(self.open_boxes.iter_mut().rev().map(|open| &mut open.from));
        marks.take_while(|mark| mark.byte > end).for_each(|mark| mark.byte = end);
        if let Some((start, _)) = &mut self.link {
            *start = (*start).min(end);
        }
    }

    /// The paragraph written so far, as the block it makes, its web addresses made links: `None`
    /// when nothing stands on any line of it. A link, style, box or run kept on one line open now
    /// carries on into the next paragraph.
    pub fn take(&mut self) -> Option<Block> {
        self.drop_space();
        let (style, link) = (self.style, self.link.as_ref().map(|(_, href)| href.clone()));
        let is_unbroken = self.unbroken_from.is_some();
        let open = self.suspend();
        self.within_link(None);
        self.keep_unbroken(false);
        // What is written last is set as its line's end is.
        if self.content.len() > self.run_start {
            self.styles.push(Styled { range: self.run_start..self.content.len(), style });
        }
        let written = std::mem::take(self);
        let opened = written.opened;
        self.setting = written.setting;
        self.style = style;
        self.link = link.map(|href| (0, href));
        self.unbroken_from = is_unbroken.then(Mark::default);
        self.opened = opened;
        self.resume(open);
        written.block()
    }

    /// The block this makes, written whole.
    fn block(mut self) -> Option<Block> {
        if self.is_empty() {
            return None;
        }
        // The last line's end starts no line after it.
        if !self.line_open && self.content.ends_with('\n') {
            self.content.pop();
            // One with nothing on it is still a line.
            let end = self.content.len();
            let mut standing = self.atoms.iter().rev().take_while(|standing| standing.at == end);
            let holds = standing.any(|standing| standing.atom.look().flows());
            if !holds && (self.content.is_empty() || self.content.ends_with('\n')) {
                self.blank_line();
            }
        }
        let shows = self.content.chars().any(|c| !c.is_whitespace() && !is_invisible(c));
        if !shows && self.atoms.is_empty() && self.boxes.is_empty() && !self.content.contains('\n') {
            self.content.clear();
            self.links.clear();
            self.unbroken.clear();
            self.styles.truncate(1);
            self.blank_line();
        }
        let end = self.content.len();
        let within = |range: &mut Range<usize>| (range.start, range.end) = (range.start.min(end), range.end.min(end));
        self.styles.iter_mut().for_each(|styled| within(&mut styled.range));
        self.links.iter_mut().for_each(|link| within(&mut link.range));
        self.boxes.iter_mut().for_each(|(_, it)| within(&mut it.over.bytes));
        self.unbroken.iter_mut().for_each(|it| within(&mut it.bytes));
        self.links.retain(|link| !link.range.is_empty());
        let addresses = text_links(&self.content, &self.links);
        self.links.extend(addresses);
        // A box outside another comes before it.
        self.boxes.sort_by_key(|(order, boxed)| (boxed.over.bytes.start, boxed.over.atoms.start, *order));
        // Kept as long as its message is: with no room for more to be written.
        self.content.shrink_to_fit();
        self.styles.shrink_to_fit();
        self.links.shrink_to_fit();
        self.atoms.shrink_to_fit();
        let text = Text::new(self.content, self.styles, self.links)
            .with_base(self.setting.base)
            .with_indent(self.setting.indent)
            .with_atoms(self.atoms)
            .with_boxes(self.boxes.into_iter().map(|(_, boxed)| boxed).collect())
            .with_unbroken(self.unbroken);
        Some(match self.setting.kind {
            LinesKind::Paragraph => Block::Paragraph(text),
            LinesKind::Heading(level) => Block::Heading(Heading { level, text }),
            LinesKind::Preformatted => Block::Preformatted(text),
        })
    }

    /// Ends what is written in a line that shows nothing, set as what is written before it is.
    fn blank_line(&mut self) {
        let start = self.content.len();
        self.content.push_str(BLANK);
        let end = self.content.len();
        match self.styles.last_mut() {
            Some(last) => {
                last.range.end = end;
                last.range.start = last.range.start.min(start);
            }
            None => self.styles.push(Styled { range: start..end, style: self.style }),
        }
    }
}

/// Whether text in either style stands as far above its line's baseline and below it as in the other.
pub(crate) fn stands_alike(a: &Style, b: &Style) -> bool {
    (a.size, a.line, a.raised, a.code, a.family) == (b.size, b.line, b.raised, b.code, b.family)
}

/// Cuts each of `ranges` that runs past `end` there: those that end last come first.
fn shorten<'a>(ranges: impl Iterator<Item = &'a mut Range<usize>>, end: usize) {
    for range in ranges.take_while(|range| range.end > end) {
        (range.start, range.end) = (range.start.min(end), end);
    }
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

/// The spaces a tab written after `text` goes on for: to the next of the stops a browser sets eight
/// letters apart.
pub(crate) fn tab(text: &str) -> &'static str {
    const STOP: &str = "        ";
    let line = text.rsplit('\n').next().unwrap_or_default();
    &STOP[line.chars().count() % STOP.len()..]
}

/// Whitespace a page shows as one space: HTML's ASCII whitespace. A no-break space is not.
pub(crate) fn is_collapsible(c: char) -> bool {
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
