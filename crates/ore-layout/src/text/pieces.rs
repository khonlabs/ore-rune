//! A block's text in the pieces its lines are filled with: words, the spaces between them, line
//! breaks, the pictures and boxes standing among them, and the edges of the boxes drawn round
//! stretches of them.

use std::ops::Range;
use std::rc::Rc;

use ore_core::document::{Block, Case, Split, Stretch, Style, Text, Weight};
use unicode_segmentation::UnicodeSegmentation;

use crate::boxes::Edges;
use crate::engine::Engine;
use crate::{Face, Font, Measure};

/// How far something in a line reaches above the line's baseline and below it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rise {
    pub above: f32,
    pub below: f32,
}

impl Rise {
    /// The room both take.
    pub fn over(self, other: Self) -> Self {
        Self { above: self.above.max(other.above), below: self.below.max(other.below) }
    }

    /// As far, `up` the line.
    pub fn raised(self, up: f32) -> Self {
        Self { above: self.above + up, below: self.below - up }
    }

    pub fn height(self) -> f32 {
        self.above + self.below
    }
}

/// How a stretch of the text is set.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Run {
    pub font: Font,
    pub style: Style,
    /// How far its letters reach, whatever is in them: what a box drawn round it goes round.
    pub letters: Rise,
    /// How far its line does.
    pub line: Rise,
    pub x_height: f32,
}

/// One piece of a line.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    pub kind: Kind,
    pub bytes: Range<usize>,
    /// Which of the text's runs it is set as.
    pub run: usize,
    pub width: f32,
    /// How narrow the box it is in may make it, broken where its page lets it be.
    pub least: f32,
    /// How many spaces are in it that a line spread to both sides makes wider.
    pub spaces: usize,
    /// Whether a line may break before it.
    pub breaks: bool,
    /// Whether one could, but for the page keeping the line whole.
    pub may_give: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Letters, `whole` where they are of a stretch kept on one line.
    Word {
        whole: bool,
    },
    /// Spaces between words, which take no room at a line's end.
    Space,
    /// A line break.
    End,
    /// The text's n-th picture or box.
    Atom(usize),
    /// The start and the end of its n-th box round a stretch.
    Open(usize),
    Close(usize),
}

/// A text in pieces, and the runs they are set as.
#[derive(Debug)]
pub(crate) struct Pieces<'d> {
    pub text: &'d Text,
    pub face: Face,
    pub runs: Vec<Run>,
    /// How each of the text's boxes round a stretch sets its own text.
    pub boxes: Vec<Run>,
    pub pieces: Vec<Piece>,
    /// How far each of its lines reaches at least.
    pub base: Run,
}

/// A place in a text: before the byte, and before the n-th of its atoms.
type Place = (usize, usize);

impl<'d> Engine<'d, '_> {
    /// `text`, all that `block` holds, in pieces.
    pub fn pieces(&self, block: &'d Block, text: &'d Text) -> Rc<Pieces<'d>> {
        let key: *const Text = text;
        if let Some(pieces) = self.pieces.borrow().get(&key) {
            return pieces.clone();
        }
        let pieces = Rc::new(self.cut(text, Face::of(block, &self.manner)));
        self.pieces.borrow_mut().insert(key, pieces.clone());
        pieces
    }

    /// How `words` in `style` are set in a block set in `face`, whose own style is `base`.
    fn run(&self, words: &str, style: Style, base: Style, face: Face) -> Run {
        let font = face.font(&style, &base);
        let extents = self.measure.extents(&font);
        let letters = Rise { above: extents.ascent.round(), below: extents.descent.round() };
        let line = match face.line(&style, font.size) {
            // Half of what the line has over goes above the letters, in whole pixels.
            Some(line) => {
                let above = letters.above + ((line - letters.height()) / 2.0).floor();
                Rise { above, below: line - above }
            }
            None => {
                let above = letters.above + (extents.gap.round() / 2.0).floor();
                let own = Rise { above, below: letters.height() + extents.gap.round() - above };
                let [above, below] = self.measure.fallbacks(words, &font).map(f32::round);
                own.over(Rise { above, below })
            }
        };
        let up = style.raised.get();
        Run { font, style, letters: letters.raised(up), line: line.raised(up), x_height: extents.x_height }
    }

    fn cut(&self, text: &'d Text, face: Face) -> Pieces<'d> {
        let run = |words: &str, style: Style| self.run(words, style, text.base(), face);
        let base = run("", Style { raised: Default::default(), ..text.base() });
        let mut cutter = Cutter {
            measure: self.measure,
            text,
            runs: Vec::with_capacity(text.styles().len() * 2 + 1),
            pieces: Vec::new(),
            may_break: false,
            may_give: false,
        };
        // The runs, those in no style included, by where they start.
        let content = text.content();
        let mut runs: Vec<Range<usize>> = Vec::with_capacity(text.styles().len() * 2 + 1);
        let mut at = 0;
        for styled in text.styles() {
            let (start, end) = (styled.range.start.max(at), styled.range.end);
            if start > at {
                runs.push(at..start);
                cutter.runs.push(run(&content[at..start], Style::default()));
            }
            if end > start {
                runs.push(start..end);
                cutter.runs.push(run(&content[start..end], styled.style));
                at = end;
            }
        }
        if at < content.len() || runs.is_empty() {
            runs.push(at..content.len());
            // With no words at all, what stands in it stands as in its block's own.
            cutter.runs.push(if content.is_empty() { base } else { run(&content[at..], Style::default()) });
        }
        cutter.cut(&runs);
        let Cutter { runs, pieces, .. } = cutter;
        let boxes = text.boxes().iter().map(|boxed| run("", boxed.style)).collect();
        Pieces { text, face, runs, boxes, pieces, base }
    }
}

/// A text being cut in pieces.
struct Cutter<'d, 'm> {
    measure: &'m dyn Measure,
    text: &'d Text,
    runs: Vec<Run>,
    pieces: Vec<Piece>,
    /// Whether a line may break before what comes next, or might if its page let it.
    may_break: bool,
    may_give: bool,
}

/// An edge of a box round a stretch, or a stretch kept whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Mark {
    Close(usize),
    Open(usize),
}

impl Cutter<'_, '_> {
    fn cut(&mut self, runs: &[Range<usize>]) {
        let text = self.text;
        let content = text.content();
        let marks = self.marks();
        let unbroken: Vec<(Place, Place)> = text.unbroken().iter().map(|stretch| self.ends(stretch)).collect();
        let breaks = self.measure.breaks(content);
        let (mut marks, mut breaks) = (marks.into_iter().peekable(), breaks.into_iter().peekable());
        let mut unbroken = unbroken.into_iter().peekable();
        let atoms = text.atoms();
        let (mut at, mut atom, mut run) = (0, 0, 0);
        loop {
            while unbroken.next_if(|(_, end)| *end <= (at, atom)).is_some() {}
            let kept = unbroken.peek().copied();
            let whole = |place: Place| kept.is_some_and(|(start, end)| start < place && place < end);
            while run + 1 < runs.len() && runs[run].end <= at {
                run += 1;
            }
            if breaks.next_if(|next| *next <= at).is_some() {
                self.may_give = true;
                self.may_break |= !whole((at, atom));
                continue;
            }
            // What closes here closes before anything opens.
            if let Some((_, mark)) = marks.next_if(|(place, _)| *place <= (at, atom)) {
                self.mark(mark, at, run);
                continue;
            }
            if let Some(standing) = atoms.get(atom).filter(|standing| standing.at <= at) {
                let flows = standing.atom.look().flows();
                let clings = flows && self.clings_before(at);
                if flows && !clings && !self.pieces.is_empty() {
                    self.may_give = true;
                    self.may_break |= !whole((at, atom));
                }
                self.push(Kind::Atom(atom), at..at, run, 0.0, 0);
                atom += 1;
                if flows {
                    let clings = content[at..].chars().next().is_some_and(clings_to_last)
                        && atoms.get(atom).is_none_or(|next| next.at > at);
                    self.may_give = !clings;
                    self.may_break = !clings && !whole((at, atom));
                }
                continue;
            }
            if at >= content.len() {
                // What is left stands at the end.
                match marks.next() {
                    Some((_, mark)) => self.mark(mark, at, run),
                    None => break,
                }
                continue;
            }
            // Letters up to where something else happens.
            let mut end = runs[run].end.min(content.len());
            for next in [breaks.peek().copied(), marks.peek().map(|(place, _)| place.0), atoms.get(atom).map(|a| a.at)]
            {
                end = next.filter(|next| *next > at).map_or(end, |next| end.min(next));
            }
            let is_whole = kept.is_some_and(|(start, end)| start.0 <= at && at < end.0);
            self.letters(at..end, run, is_whole);
            at = end;
        }
    }

    /// The pieces of the letters `bytes`, of one run, none of which a line breaks between.
    fn letters(&mut self, bytes: Range<usize>, run: usize, whole: bool) {
        let content = self.text.content();
        let mut at = bytes.start;
        while at < bytes.end {
            let rest = &content[at..bytes.end];
            if rest.starts_with('\n') {
                self.push(Kind::End, at..at + 1, run, 0.0, 0);
                (self.may_break, self.may_give) = (false, false);
                at += 1;
                continue;
            }
            let is_space = |c: char| matches!(c, ' ' | '\t');
            let spaced = rest.starts_with(is_space);
            let end = rest.find(|c| c == '\n' || is_space(c) != spaced).map_or(bytes.end, |end| at + end);
            let spaces = content[at..end].chars().filter(|c| matches!(c, ' ' | '\u{a0}')).count();
            let width = self.advance(at..end, run) + spaces as f32 * self.runs[run].style.spacing.get();
            let kind = if spaced { Kind::Space } else { Kind::Word { whole } };
            let after_atom = matches!(self.pieces.last().map(|piece| piece.kind), Some(Kind::Atom(_)));
            self.push(kind, at..end, run, width, spaces);
            if !spaced && self.runs[run].style.split != Split::Longer {
                let letters = content[at..end].grapheme_indices(true);
                let widths = letters.map(|(from, one)| self.advance(at + from..at + from + one.len(), run));
                let widest = widths.fold(0.0, f32::max);
                self.pieces.iter_mut().rev().take(1).for_each(|piece| piece.least = widest);
            }
            if spaced && after_atom {
                (self.may_break, self.may_give) = (!whole, true);
            }
            at = end;
        }
    }

    fn mark(&mut self, mark: Mark, at: usize, run: usize) {
        let (index, opens) = match mark {
            Mark::Open(index) => (index, true),
            Mark::Close(index) => (index, false),
        };
        let look = &self.text.boxes()[index].look;
        let edges = Edges::of(look, 0.0);
        let margin = look.margin.map(|margin| margin.of(0.0));
        if opens {
            self.push(Kind::Open(index), at..at, run, margin.left + edges.left(), 0);
        } else {
            let width = edges.border.right + edges.padding.right + margin.right;
            self.push(Kind::Close(index), at..at, run, width, 0);
        }
    }

    fn push(&mut self, kind: Kind, bytes: Range<usize>, run: usize, width: f32, spaces: usize) {
        // A box's end, and what stands beside the line, leave where it may break to what follows.
        let takes = match kind {
            Kind::Close(_) => false,
            Kind::Atom(index) => self.text.atoms()[index].atom.look().flows(),
            _ => true,
        };
        let breaks = takes && std::mem::take(&mut self.may_break);
        let may_give = takes && std::mem::take(&mut self.may_give);
        self.pieces.push(Piece { kind, bytes, run, width, least: width, spaces, breaks, may_give });
    }

    /// How wide the letters `bytes` are, set as `run`.
    fn advance(&self, bytes: Range<usize>, run: usize) -> f32 {
        advance(self.measure, self.text.content(), bytes, &self.runs[run])
    }

    /// Whether the letter before `at` lets no line break after it.
    fn clings_before(&self, at: usize) -> bool {
        let stands = matches!(self.pieces.last().map(|piece| piece.kind), Some(Kind::Word { .. }));
        stands && self.text.content()[..at].ends_with(is_glue)
    }

    /// Where the boxes drawn round stretches of the text start and end, in the order a line meets
    /// them.
    fn marks(&self) -> Vec<(Place, Mark)> {
        let mut marks = Vec::with_capacity(self.text.boxes().len() * 2);
        // By place; at one, those that end before those that start, but for one with nothing in it.
        for (index, boxed) in self.text.boxes().iter().enumerate() {
            let (start, end) = self.ends(&boxed.over);
            let empty = start == end;
            marks.push((start, 1, index as isize, Mark::Open(index)));
            // The innermost closes first.
            let order = if empty { 1 } else { 0 };
            marks.push((end, order, if empty { index as isize } else { -(index as isize) }, Mark::Close(index)));
        }
        marks.sort_by_key(|(place, order, index, mark)| (*place, *order, *index, matches!(mark, Mark::Close(_))));
        marks.into_iter().map(|(place, _, _, mark)| (place, mark)).collect()
    }

    /// Where `stretch` starts and ends.
    fn ends(&self, stretch: &Stretch) -> (Place, Place) {
        let Stretch { bytes, atoms } = stretch;
        let standing = self.text.atoms();
        if atoms.is_empty() {
            let first = standing.partition_point(|atom| atom.at <= bytes.start);
            let least = standing.partition_point(|atom| atom.at < bytes.start);
            if bytes.is_empty() {
                let place = (bytes.start, atoms.start.clamp(least, first));
                return (place, place);
            }
            let last = standing.partition_point(|atom| atom.at < bytes.end);
            return ((bytes.start, first), (bytes.end, last));
        }
        ((bytes.start, atoms.start), (bytes.end, atoms.end))
    }
}

/// The letters `bytes` of `content` as they are drawn in `case`.
pub(super) fn shown(content: &str, bytes: Range<usize>, case: Option<Case>) -> std::borrow::Cow<'_, str> {
    let letters = &content[bytes.clone()];
    match case {
        None => letters.into(),
        Some(Case::Upper) => letters.to_uppercase().into(),
        Some(Case::Lower) => letters.to_lowercase().into(),
        Some(Case::Words) => {
            let mut inside = content[..bytes.start].chars().next_back().is_some_and(char::is_alphanumeric);
            let mut words = String::with_capacity(letters.len());
            for letter in letters.chars() {
                if inside {
                    words.push(letter);
                } else {
                    words.extend(letter.to_uppercase());
                }
                inside = letter.is_alphanumeric() || inside && letter == '\'';
            }
            words.into()
        }
    }
}

/// How wide the letters `bytes` of `content` are, set as `run`.
pub(super) fn advance(measure: &dyn Measure, content: &str, bytes: Range<usize>, run: &Run) -> f32 {
    measure.advance(&shown(content, bytes, run.style.case), &run.font)
}

/// How much of the letters `bytes` fits in `free`, in whole letters, at least one where `least`
/// says, and how wide that is.
pub(super) fn fitting(
    measure: &dyn Measure,
    content: &str,
    bytes: Range<usize>,
    run: &Run,
    free: f32,
    least: bool,
) -> (usize, f32) {
    let width = |end: usize| advance(measure, content, bytes.start..end, run);
    let mut letters = content[bytes.clone()].grapheme_indices(true).map(|(at, one)| bytes.start + at + one.len());
    // Looked through a line's worth and then twice as far each time: a word may go on for many lines.
    let mut ends: Vec<usize> = letters.by_ref().take(LINE).collect();
    while ends.last().is_some_and(|end| *end < bytes.end && width(*end) <= free) {
        ends.extend(letters.by_ref().take(ends.len()));
    }
    let fits = ends.partition_point(|end| width(*end) <= free);
    let count = if least { fits.max(1) } else { fits };
    match count.checked_sub(1).and_then(|last| ends.get(last)) {
        Some(end) => (*end, width(*end)),
        None => (bytes.start, 0.0),
    }
}

/// About how many letters a line takes.
const LINE: usize = 64;

/// Characters a line breaks on neither side of.
fn is_glue(c: char) -> bool {
    matches!(c, '\u{a0}' | '\u{202f}' | '\u{2060}' | '\u{feff}')
}

/// Characters no line starts with, after a picture or a box.
fn clings_to_last(c: char) -> bool {
    is_glue(c) || matches!(c, ' ' | '.' | ',' | '!' | '?' | ':' | ';' | ')' | ']' | '}' | '/' | '\u{2019}' | '\u{201d}')
}

/// The reader's own typeface, `size` large.
pub(crate) fn plain_font(size: f32) -> Font {
    Font { family: None, code: false, size, weight: Weight::NORMAL, italic: false, tracking: 0.0 }
}
