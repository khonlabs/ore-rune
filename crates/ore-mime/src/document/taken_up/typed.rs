//! A page as the composer writes one ([`typed`]): lines of words, each a paragraph's, a list's or a
//! quote's, with marks over them and pictures among them. No word is lost: what else a page has, such
//! as a table, goes as the words in it, and it is said that it was there ([`Typed::is_reduced`]).

use std::ops::Range;

use ore_core::copied::is_emoji;
use ore_core::document::{
    Alignment, Atom, Block, Color, Extent, FamilyId, Flex, Frame, Grid, Heading, Image, ImageSource, Length, List,
    ListKind, Marker, Px, READING, Side, Space, Style, Table, Text, plain,
};
use ore_core::formatting::{Line, Mark, Marked};
use ore_core::{Document, Formatting, picture_label};

use super::plain_id;

/// What a page says, as the composer writes it.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Typed {
    pub text: String,
    pub formatting: Formatting,
    /// The Content-IDs of the pictures set in it, as Ore sends them.
    pub pictures: Vec<String>,
    /// Whether the page has what the composer writes none of.
    pub is_reduced: bool,
}

/// `document` as the composer writes it, a picture of a Content-ID set in it where `holds` says the
/// draft holds it.
pub(super) fn typed(document: &Document, holds: impl Fn(&str) -> bool) -> Typed {
    let mut writer = Writer {
        document,
        holds: &holds,
        typed: Typed { is_reduced: document.canvas.fill.is_some_and(|fill| fill != Color::WHITE), ..Typed::default() },
        next: Line::Paragraph,
        quotes: 0,
        level: 0,
        joins: false,
        font: None,
    };
    writer.blocks(&document.blocks);
    let mut typed = writer.typed;
    // Blank lines at its end say nothing.
    typed.text.truncate(typed.text.trim_end_matches('\n').len());
    typed.formatting.lines.truncate(typed.text.split('\n').count());
    while typed.formatting.lines.last() == Some(&Line::Paragraph) {
        typed.formatting.lines.pop();
    }
    typed
}

/// How high the room between two blocks is, in points, from when on it is a blank line.
const BLANK_LINE: f32 = 8.0;

/// How dark a grey is a page's own ink rather than a colour of the text.
const INK: u8 = 0x33;

/// The most marks over any one word.
const MAX_MARKS: usize = 8;

struct Writer<'d> {
    document: &'d Document,
    holds: &'d dyn Fn(&str) -> bool,
    typed: Typed,
    /// What the next line is.
    next: Line,
    /// How many quotes it is in.
    quotes: usize,
    /// How many lists it is in.
    level: u8,
    /// It goes on the line before it, a tab apart: the next cell of a table's row.
    joins: bool,
    /// How the first words are set: text set in another way is the person's choice, while all of it set
    /// in one is that of the program it was written in.
    font: Option<Font>,
}

impl Writer<'_> {
    fn blocks(&mut self, blocks: &[Block]) {
        for (n, block) in blocks.iter().enumerate() {
            match block {
                Block::Paragraph(text) => self.lines(text, false),
                Block::Heading(Heading { text, .. }) => {
                    self.typed.is_reduced = true;
                    self.lines(text, true);
                }
                Block::Preformatted(text) => {
                    self.typed.is_reduced = true;
                    self.lines(text, false);
                }
                Block::Quote(quote) => {
                    let around = std::mem::replace(&mut self.next, Line::Quote);
                    self.quotes += 1;
                    self.blocks(&quote.blocks);
                    self.quotes -= 1;
                    self.next = around;
                }
                Block::List(list) => self.list(list),
                Block::Table(table) => self.table(table),
                Block::Image(image) => {
                    self.line();
                    self.picture(image);
                }
                Block::Frame(Frame { look, blocks, .. }) => {
                    let is_aside = |align: Alignment| align.side != Side::Left;
                    self.typed.is_reduced |= look.paints() || look.alignment.is_some_and(is_aside);
                    self.blocks(blocks);
                }
                Block::Flex(Flex { items, .. }) | Block::Grid(Grid { items, .. }) => {
                    self.typed.is_reduced = true;
                    items.iter().for_each(|item| self.blocks(&item.blocks));
                }
                Block::Rule => self.typed.is_reduced = true,
                Block::Space(space) => {
                    let beside = [n.checked_sub(1), Some(n + 1)].map(|n| n.and_then(|n| blocks.get(n)));
                    if is_blank_line(*space, beside) {
                        self.line();
                    }
                }
            }
        }
    }

    /// Starts a line, which goes on as the one after it does: more of a list's item is under its words.
    fn line(&mut self) {
        let Typed { text, formatting, .. } = &mut self.typed;
        if std::mem::take(&mut self.joins) {
            text.push('\t');
            return;
        }
        if !formatting.lines.is_empty() {
            text.push('\n');
        }
        formatting.lines.push(self.next);
        if matches!(self.next, Line::Bullet(_) | Line::Numbered(_)) {
            self.next = Line::Continued;
        }
    }

    /// The lines of `text`, all of them bold where they are a heading's.
    fn lines(&mut self, text: &Text, is_heading: bool) {
        self.typed.is_reduced |= text.boxes().iter().any(|boxed| boxed.look.paints());
        let mut start = 0;
        for line in text.content().split('\n') {
            let over = start..start + line.len();
            start = over.end + 1;
            self.line();
            let first = text.atoms().partition_point(|standing| standing.at < over.start);
            let atoms = text.atoms()[first..].iter().take_while(|standing| standing.at <= over.end);
            let mut atoms = atoms.peekable();
            if line.trim().is_empty() && atoms.peek().is_none() {
                continue;
            }
            if self.quotes > 1 {
                // The composer quotes one level: a quote inside that is marked as plain text marks one.
                self.words(&format!("{} ", ">".repeat(self.quotes - 1)), &[]);
            }
            for run in runs(text, &over) {
                while let Some(standing) = atoms.next_if(|standing| standing.at <= run.start) {
                    self.atom(&standing.atom);
                }
                // A picture stands inside the run: the words before it, then it, then those after.
                let mut from = run.start;
                while let Some(standing) = atoms.next_if(|standing| standing.at < run.end) {
                    self.run(text, from..standing.at, is_heading);
                    self.atom(&standing.atom);
                    from = standing.at;
                }
                self.run(text, from..run.end, is_heading);
            }
            atoms.for_each(|standing| self.atom(&standing.atom));
        }
    }

    /// `range` of `text`, set in one style and in one link or none.
    fn run(&mut self, text: &Text, range: Range<usize>, is_heading: bool) {
        let words = &text.content()[range.clone()];
        if words.is_empty() {
            return;
        }
        let styled = text.styles().partition_point(|styled| styled.range.end <= range.start);
        let styled = text.styles().get(styled).filter(|styled| styled.range.start <= range.start);
        let style = styled.map_or(text.base(), |styled| styled.style);
        let link = text.links().partition_point(|link| link.range.end <= range.start);
        let link = text.links().get(link).filter(|link| link.range.start <= range.start).map(|link| &link.href);
        if !words.trim().is_empty() {
            let font = Font::of(&style);
            self.typed.is_reduced |= !is_heading && *self.font.get_or_insert(font) != font || is_dressed(&style);
        }
        let mut marks: Vec<Mark> = link.map(|href| Mark::Link(href.as_str().to_owned())).into_iter().collect();
        marks.extend(
            style
                .color
                .filter(|color| !is_ink(*color))
                .map(|Color { r, g, b, .. }| Mark::Color(format!("#{r:02x}{g:02x}{b:02x}"))),
        );
        let set = [
            (style.is_bold() || is_heading, Mark::Bold),
            (style.italic, Mark::Italic),
            (style.underline, Mark::Underline),
            (style.strike, Mark::Strike),
        ];
        marks.extend(set.into_iter().filter(|(is_set, _)| *is_set).map(|(_, mark)| mark));
        self.words(words, &marks);
    }

    /// `words`, under `marks`: the ones before them go on over these where they are the same.
    fn words(&mut self, words: &str, marks: &[Mark]) {
        let Typed { text, formatting, .. } = &mut self.typed;
        let start = text.len();
        // A page writes a space it keeps as one that doesn't break.
        text.push_str(&words.replace('\u{a0}', " "));
        for mark in marks {
            let mut before = formatting.marks.iter_mut().rev().take(MAX_MARKS);
            match before.find(|before| before.range.end == start && before.mark == *mark) {
                Some(before) => before.range.end = text.len(),
                None => formatting.marks.push(Marked { range: start..text.len(), mark: mark.clone() }),
            }
        }
    }

    fn atom(&mut self, atom: &Atom) {
        match atom {
            Atom::Image(image) => self.picture(image),
            // A box in a line, such as a button: its words.
            Atom::Frame(Frame { blocks, link, .. }) => {
                self.typed.is_reduced = true;
                let link = link.as_ref().map(|href| Mark::Link(href.as_str().to_owned()));
                self.words(&plain(blocks).replace('\n', " "), link.as_slice());
            }
        }
    }

    /// `image`, over the words that name it: those alone for one the draft doesn't hold.
    fn picture(&mut self, image: &Image) {
        if is_emoji(&image.alt) {
            return self.words(&image.alt, &[]);
        }
        let mut marks: Vec<Mark> = image.link.iter().map(|href| Mark::Link(href.as_str().to_owned())).collect();
        let held = match self.document.sources().get(image.source.index()) {
            Some(ImageSource::Attached(id)) => Some(plain_id(id)).filter(|id| (self.holds)(id)),
            _ => None,
        };
        match held {
            Some(id) => {
                let width = image.look.width.and_then(Extent::length).and_then(Length::fixed);
                let width = width.map(|width| width.round() as u32).filter(|&width| width > 0);
                marks.push(Mark::Picture { id: id.clone(), width });
                self.typed.pictures.push(id);
            }
            None => self.typed.is_reduced = true,
        }
        self.words(&picture_label(&image.alt), &marks);
    }

    /// The items of `list`, a level in from the list it is in. In a quote they are lines of that: the
    /// composer has none that are both.
    fn list(&mut self, list: &List) {
        let around = self.next;
        let (level, in_quote) = (self.level, self.quotes > 0);
        let first = match list.kind {
            ListKind::Bullets => 1,
            ListKind::Numbers { start } => start,
        };
        self.typed.is_reduced |= in_quote || first != 1;
        self.level = level.saturating_add(1);
        for (n, item) in (first..).zip(&list.items) {
            let is_counted =
                matches!(item.marker, Marker::Own | Marker::Decimal) && item.number.is_none_or(|own| own == n);
            self.typed.is_reduced |= list.kind != ListKind::Bullets && !is_counted;
            self.next = match list.kind {
                _ if in_quote => Line::Quote,
                ListKind::Bullets => Line::Bullet(level),
                ListKind::Numbers { .. } => Line::Numbered(level),
            };
            let before = self.typed.formatting.lines.len();
            self.blocks(&item.blocks);
            if self.typed.formatting.lines.len() == before {
                self.line();
            }
        }
        self.level = level;
        self.next = if matches!(around, Line::Bullet(_) | Line::Numbered(_)) { Line::Continued } else { around };
    }

    /// The cells of `table`, each row's a tab apart on lines of its own.
    fn table(&mut self, table: &Table) {
        self.typed.is_reduced = true;
        self.blocks(&table.caption);
        for row in &table.rows {
            let before = self.typed.formatting.lines.len();
            for (n, cell) in row.iter().enumerate() {
                self.joins = n > 0;
                self.blocks(&cell.blocks);
                // A cell that says nothing keeps its place.
                if self.joins || self.typed.formatting.lines.len() == before {
                    self.line();
                }
            }
        }
    }
}

/// What the words of a program's mail are set in, where the person sets nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Font {
    size: Option<Px>,
    family: Option<FamilyId>,
    is_code: bool,
}

impl Font {
    fn of(style: &Style) -> Self {
        Self { size: style.size, family: style.family, is_code: style.code }
    }
}

/// Whether `style` sets words in a way no mark of the composer's does, whatever font they are in.
fn is_dressed(style: &Style) -> bool {
    style.background.is_some_and(|background| !background.is_clear() && background != Color::WHITE)
        || style.overline
        || style.case.is_some()
        || !style.raised.is_zero()
}

/// Whether `color` is the ink a page is written in, which the reader's own stands for, rather than one
/// chosen for some words: black, or the dark grey mail programs write in.
fn is_ink(color: Color) -> bool {
    let Color { r, g, b, .. } = color;
    r == g && g == b && r <= INK
}

/// Whether the room `space` between the blocks `beside` it is a blank line. That around a list or a
/// quote is what every page leaves there.
fn is_blank_line(space: Space, beside: [Option<&Block>; 2]) -> bool {
    let is_words = |block: Option<&Block>| {
        block.is_some_and(|block| !matches!(block, Block::List(_) | Block::Quote(_) | Block::Rule))
    };
    beside.into_iter().all(is_words) && space.as_read(READING) >= BLANK_LINE
}

/// `over`, a line of `text`, cut where a style or a link starts or ends.
fn runs(text: &Text, over: &Range<usize>) -> Vec<Range<usize>> {
    let (styles, links) = (text.styles(), text.links());
    let styles = styles[styles.partition_point(|styled| styled.range.end <= over.start)..].iter();
    let links = links[links.partition_point(|link| link.range.end <= over.start)..].iter();
    let styles = styles.map(|styled| &styled.range).take_while(|range| range.start < over.end);
    let links = links.map(|link| &link.range).take_while(|range| range.start < over.end);
    let mut edges = vec![over.start, over.end];
    edges.extend(styles.chain(links).flat_map(|range| [range.start, range.end]).filter(|at| over.contains(at)));
    edges.sort_unstable();
    edges.dedup();
    edges.windows(2).map(|run| run[0]..run[1]).collect()
}
