//! A line or more of text as a page sets it: its words, how each run of them is set, its links, and
//! the pictures and boxes standing among them.

use std::ops::Range;

use super::look::{Length, Look, Style};
use super::{Atom, Frame, Href, Image};

/// Text with its styled runs, its links, the pictures and boxes standing among its words, and the
/// boxes drawn round stretches of them. Every range is of whole characters of the text; links don't
/// overlap; an atom stands before a character's start or at the end. [`Text::new`] and the
/// `with_…` that follow it keep it so, whatever they are handed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Text {
    content: String,
    /// How the block it fills is set: what its lines are at least as tall as, and what a run says
    /// nothing of.
    base: Style,
    /// Room before its first line, or, negative, how far that line stands out.
    indent: Length,
    styles: Vec<Styled>,
    links: Vec<LinkSpan>,
    /// By where they stand, in the order the page set them.
    atoms: Vec<TextAtom>,
    /// The boxes drawn round stretches of it, an outer one before those inside it.
    boxes: Vec<TextBox>,
    /// The stretches its lines may not break inside, each kept on one line as its page set it
    /// (`white-space: nowrap`), by where they start. Its lines may still break between two that
    /// meet.
    unbroken: Vec<Stretch>,
}

impl Text {
    /// `content` with `styles` and `links`, dropping any range that is empty, runs past the text
    /// or cuts a character, and any link that overlaps the one before it.
    pub fn new(content: String, mut styles: Vec<Styled>, mut links: Vec<LinkSpan>) -> Self {
        styles.retain(|styled| fits(&content, &styled.range) && !styled.style.is_plain());
        styles.sort_by_key(|styled| styled.range.start);
        links.retain(|link| fits(&content, &link.range));
        links.sort_by_key(|link| link.range.start);
        let mut end = 0;
        links.retain(|link| {
            let apart = link.range.start >= end;
            if apart {
                end = link.range.end;
            }
            apart
        });
        Self { content, styles, links, ..Self::default() }
    }

    /// Text in no style and with no links.
    pub fn plain(content: impl Into<String>) -> Self {
        Self { content: content.into(), ..Self::default() }
    }

    /// A line of `atoms` with no words beside them.
    pub fn of_atoms(atoms: Vec<Atom>) -> Self {
        Self::default().with_atoms(atoms.into_iter().map(|atom| TextAtom { at: 0, atom }).collect())
    }

    /// This text filling a block set in `base`.
    pub fn with_base(self, base: Style) -> Self {
        Self { base, ..self }
    }

    /// This text with `indent` before its first line.
    pub fn with_indent(self, indent: Length) -> Self {
        Self { indent, ..self }
    }

    /// This text with `atoms` standing among its words, dropping any that stands past its end or
    /// inside a character.
    pub fn with_atoms(mut self, mut atoms: Vec<TextAtom>) -> Self {
        atoms.retain(|atom| self.content.is_char_boundary(atom.at));
        atoms.sort_by_key(|atom| atom.at);
        self.atoms = atoms;
        self
    }

    /// This text with `boxes` drawn round stretches of it, once its [atoms](Self::with_atoms)
    /// stand in it, dropping any that runs past its end or cuts a character. A box outside another
    /// comes before it.
    pub fn with_boxes(mut self, mut boxes: Vec<TextBox>) -> Self {
        boxes.retain(|boxed| self.holds(&boxed.over));
        self.boxes = boxes;
        self
    }

    /// This text with its lines kept from breaking inside each of `runs`, once its
    /// [atoms](Self::with_atoms) stand in it, dropping any that holds nothing, runs past its end or
    /// cuts a character.
    pub fn with_unbroken(mut self, mut runs: Vec<Stretch>) -> Self {
        runs.retain(|run| !run.is_empty() && self.holds(run));
        runs.sort_by_key(|run| (run.bytes.start, run.atoms.start));
        self.unbroken = runs;
        self
    }

    /// Whether `over` is a stretch of whole characters and atoms of this text.
    fn holds(&self, over: &Stretch) -> bool {
        let Stretch { bytes, atoms } = over;
        bytes.start <= bytes.end
            && self.content.is_char_boundary(bytes.start)
            && self.content.is_char_boundary(bytes.end)
            && atoms.start <= atoms.end
            && atoms.end <= self.atoms.len()
    }

    /// The text of byte `range`, whole characters of it, and everything within it, what crosses
    /// either end cut there. An atom at `range.end` stands before the character there, so it is the
    /// next slice's, unless the text ends there.
    pub fn slice(&self, range: Range<usize>) -> Self {
        let end = range.end.min(self.content.len());
        let start = range.start.min(end);
        let last = end == self.content.len();
        let first_atom = self.atoms.partition_point(|atom| atom.at < start);
        let end_atom = if last { self.atoms.len() } else { self.atoms.partition_point(|atom| atom.at < end) };
        let end_atom = end_atom.max(first_atom);
        let within = |over: &Range<usize>| over.start.clamp(start, end) - start..over.end.clamp(start, end) - start;
        let stretch = |over: &Stretch| Stretch {
            bytes: within(&over.bytes),
            atoms: over.atoms.start.clamp(first_atom, end_atom) - first_atom
                ..over.atoms.end.clamp(first_atom, end_atom) - first_atom,
        };
        let styles = self.styles.iter().map(|styled| Styled { range: within(&styled.range), ..*styled });
        let links = self.links.iter().map(|link| LinkSpan { range: within(&link.range), href: link.href.clone() });
        let atoms = self.atoms[first_atom..end_atom]
            .iter()
            .map(|standing| TextAtom { at: standing.at - start, atom: standing.atom.clone() });
        let boxes = self.boxes.iter().filter_map(|boxed| {
            let over = stretch(&boxed.over);
            (!over.is_empty() || boxed.over.is_empty()).then(|| TextBox { over, ..boxed.clone() })
        });
        Self::new(self.content[start..end].to_owned(), styles.collect(), links.collect())
            .with_base(self.base)
            .with_indent(if start == 0 { self.indent } else { Length::ZERO })
            .with_atoms(atoms.collect())
            .with_boxes(boxes.collect())
            .with_unbroken(self.unbroken.iter().map(stretch).collect())
    }

    /// The text up to byte `at`, a character's start, without the whitespace that ends it, and
    /// what stands in it: no link that goes on past it.
    pub(super) fn before(&self, at: usize) -> Text {
        let at = at.min(self.content.len());
        let end = self.content[..at].trim_end().len();
        let kept = self.slice(0..at);
        let atoms = kept.atoms.iter().map(|standing| TextAtom { at: standing.at.min(end), ..standing.clone() });
        let atoms = atoms.collect();
        let within = |range: &Range<usize>| range.start.min(end)..range.end.min(end);
        let stretch = |over: &Stretch| Stretch { bytes: within(&over.bytes), atoms: over.atoms.clone() };
        let styles = kept.styles.iter().map(|styled| Styled { range: within(&styled.range), ..*styled });
        let links = self.links.iter().filter(|link| link.range.end <= end).cloned();
        Text::new(self.content[..end].to_owned(), styles.collect(), links.collect())
            .with_base(self.base)
            .with_indent(self.indent)
            .with_atoms(atoms)
            .with_boxes(
                kept.boxes.iter().map(|boxed| TextBox { over: stretch(&boxed.over), ..boxed.clone() }).collect(),
            )
            .with_unbroken(kept.unbroken.iter().map(stretch).collect())
    }

    /// The text from byte `at`, a character's start, and what stands in it: no link that started
    /// before it.
    pub(super) fn after(&self, at: usize) -> Text {
        let at = at.min(self.content.len());
        let mut rest = self.slice(at..self.content.len());
        rest.links = self
            .links()
            .iter()
            .filter(|link| link.range.start >= at)
            .map(|link| LinkSpan { range: link.range.start - at..link.range.end - at, href: link.href.clone() })
            .collect();
        rest
    }

    pub fn content(&self) -> &str {
        &self.content
    }

    /// How the block it fills is set.
    pub fn base(&self) -> Style {
        self.base
    }

    /// Room before its first line.
    pub fn indent(&self) -> Length {
        self.indent
    }

    /// The runs set in a style other than plain, by where they start.
    pub fn styles(&self) -> &[Styled] {
        &self.styles
    }

    /// The links, by where they start.
    pub fn links(&self) -> &[LinkSpan] {
        &self.links
    }

    /// Has `f` change each style in it, the text's own, its runs' and its boxes', and says whether
    /// all it is of is in one link.
    pub(super) fn restyle(&mut self, f: impl Fn(&mut Style, bool)) {
        let links = &self.links;
        let in_link = |range: &Range<usize>| {
            let link = links.partition_point(|link| link.range.end < range.end);
            links.get(link).is_some_and(|link| link.range.start <= range.start)
        };
        f(&mut self.base, false);
        self.styles.iter_mut().for_each(|Styled { range, style }| f(style, in_link(range)));
        self.styles.retain(|styled| !styled.style.is_plain());
        self.boxes.iter_mut().for_each(|boxed| f(&mut boxed.style, in_link(&boxed.over.bytes)));
    }

    /// The pictures and boxes standing among its words.
    pub(super) fn atoms_mut(&mut self) -> impl Iterator<Item = &mut Atom> {
        self.atoms.iter_mut().map(|standing| &mut standing.atom)
    }

    /// The pictures and boxes standing among its words, by where they stand.
    pub fn atoms(&self) -> &[TextAtom] {
        &self.atoms
    }

    /// The pictures standing among its words, by where they stand.
    pub fn pictures(&self) -> impl Iterator<Item = &Image> {
        self.atoms.iter().filter_map(|standing| match &standing.atom {
            Atom::Image(image) => Some(image),
            Atom::Frame(_) => None,
        })
    }

    /// The boxes standing among its words, by where they stand.
    pub fn frames(&self) -> impl Iterator<Item = &Frame> {
        self.atoms.iter().filter_map(|standing| match &standing.atom {
            Atom::Frame(frame) => Some(frame),
            Atom::Image(_) => None,
        })
    }

    /// The boxes drawn round stretches of it, an outer one before those inside it.
    pub fn boxes(&self) -> &[TextBox] {
        &self.boxes
    }

    /// The stretches its lines may not break inside, by where they start.
    pub fn unbroken(&self) -> &[Stretch] {
        &self.unbroken
    }

    /// Whether it holds nothing at all: no word, no space, and no picture or box.
    pub fn is_empty(&self) -> bool {
        self.content.is_empty() && self.atoms.is_empty()
    }

    /// Whether it shows nothing: only whitespace, and no picture or box.
    pub fn is_blank(&self) -> bool {
        self.atoms.is_empty() && self.content.trim().is_empty()
    }
}

/// Whether `range` is a run of `content`: not empty, within it, and of whole characters.
fn fits(content: &str, range: &Range<usize>) -> bool {
    range.start < range.end
        && range.end <= content.len()
        && content.is_char_boundary(range.start)
        && content.is_char_boundary(range.end)
}

/// A run of text in a style.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Styled {
    pub range: Range<usize>,
    pub style: Style,
}

/// A run of text that is a link.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LinkSpan {
    pub range: Range<usize>,
    pub href: Href,
}

/// A picture or a box standing among a text's words, as a page sets an icon, a badge or a button in
/// a line: before byte `at` of the text, or at its end.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextAtom {
    pub at: usize,
    pub atom: Atom,
}

/// A stretch of a text: the characters it is over, and which of the text's atoms are in it, as an
/// atom at either end of the characters may be in it or beside it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Stretch {
    pub bytes: Range<usize>,
    pub atoms: Range<usize>,
}

impl Stretch {
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty() && self.atoms.is_empty()
    }
}

/// The characters of a text with no atoms beside them.
impl From<Range<usize>> for Stretch {
    fn from(bytes: Range<usize>) -> Self {
        Self { bytes, atoms: 0..0 }
    }
}

/// An inline element's box round a stretch of a line, which breaks where the line does: its fill,
/// frame and padding (`<a style="padding: 8px; background: …">`), and how its own text is set, which
/// every line it is on is at least as tall as, whatever the text in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextBox {
    pub over: Stretch,
    pub look: Look,
    pub style: Style,
}

#[cfg(test)]
mod tests;
