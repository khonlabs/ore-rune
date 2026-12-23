//! The fragments a block's lines come to: one text wherever that reads, selects and copies right.
//!
//! What stands among a text's words and says something itself (a badge, a button, a column of its
//! own) is a text inside a text. Dragged across, the two would each claim the point in both, so a
//! line one stands on is a text up to it, that one, and a text after it, in the order they read. A
//! picture says nothing to select, and leaves the text around it whole.

use std::ops::Range;

use ore_core::document::Text;

use crate::{Fragment, Line, Lines, Shown, Slot};

/// What stands on a line among its words.
pub(super) struct Held<'d> {
    pub line: usize,
    /// Which of the line's slots it stands in.
    pub slot: usize,
    /// How far along the line that starts and ends.
    pub along: [f32; 2],
    /// Its fragments, each at its place in the block.
    pub fragments: Vec<Fragment<'d>>,
}

/// The fragments of a block `size` large that says `lines`, with what is `held` on them, in order.
pub(super) fn parts<'d>(lines: Lines<'d>, held: Vec<Held<'d>>, size: [f32; 2]) -> Vec<Fragment<'d>> {
    let Lines { lines: all, .. } = lines;
    let whole = Lines { lines: Vec::new(), ..lines };
    let mut parts = Parts { whole, size, together: Vec::new(), among: Vec::new(), parts: Vec::new() };
    let mut held = held.into_iter().peekable();
    for (n, line) in all.into_iter().enumerate() {
        let on: Vec<Held<'d>> = std::iter::from_fn(|| held.next_if(|held| held.line == n)).collect();
        if on.iter().any(|held| says(&held.fragments)) {
            parts.end();
            parts.part(line, on);
        } else {
            parts.together.push(line);
            parts.among.extend(on.into_iter().flat_map(|held| held.fragments));
        }
    }
    parts.end();
    parts.parts
}

/// Whether any of `fragments` is text.
fn says(fragments: &[Fragment<'_>]) -> bool {
    fragments.iter().any(|fragment| match &fragment.shown {
        Shown::Text(_) => true,
        Shown::Box(boxed) => says(&boxed.inside),
        _ => false,
    })
}

struct Parts<'d> {
    /// The text, with none of its lines.
    whole: Lines<'d>,
    size: [f32; 2],
    /// The lines that go on as one text, and what stands among them.
    together: Vec<Line>,
    among: Vec<Fragment<'d>>,
    parts: Vec<Fragment<'d>>,
}

impl<'d> Parts<'d> {
    /// Ends the text the lines so far are.
    fn end(&mut self) {
        let mut lines = std::mem::take(&mut self.together);
        let (Some(first), Some(last)) = (lines.first(), lines.last()) else { return };
        let (top, bottom, over) = (first.top, last.top + last.height, first.range.start..last.range.end);
        // Lines with nothing on them are blank ones, but where something else is.
        if self.among.is_empty() || shows(self.whole.text, &over) {
            lines.iter_mut().for_each(|line| line.top -= top);
            self.text(lines, [0.0, top], [self.size[0], bottom - top]);
        }
        self.parts.append(&mut self.among);
    }

    /// Adds `line` in parts, before and after each of what is `held` on it that says something.
    fn part(&mut self, line: Line, held: Vec<Held<'d>>) {
        let mut from = (line.range.start, 0, 0.0);
        let mut among = Vec::new();
        for mut held in held {
            if !says(&held.fragments) {
                among.append(&mut held.fragments);
                continue;
            }
            let to = (line.slots[held.slot].at, held.slot, held.along[0]);
            self.stretch(&line, from, to);
            self.parts.append(&mut among);
            self.parts.append(&mut held.fragments);
            from = (to.0, held.slot + 1, held.along[1]);
        }
        self.stretch(&line, from, (line.range.end, line.slots.len(), line.width));
        self.parts.append(&mut among);
    }

    /// Adds the stretch of `line` between two places on it, each a byte of its text, a slot of its
    /// own and how far along it is, where it shows anything.
    fn stretch(&mut self, line: &Line, from: (usize, usize, f32), to: (usize, usize, f32)) {
        let range = from.0..to.0;
        if !shows(self.whole.text, &range) {
            return;
        }
        let width = to.2 - from.2;
        let along = if self.whole.right_to_left { line.width - to.2 } else { from.2 };
        let (at, size) = ([line.left + along, line.top], [width, line.height]);
        let slots: Vec<Slot> = line.slots[from.1..to.1].to_vec();
        self.text(vec![Line { range, left: 0.0, width, top: 0.0, slots, ..line.clone() }], at, size);
    }

    fn text(&mut self, mut lines: Vec<Line>, at: [f32; 2], size: [f32; 2]) {
        // What follows is another text.
        if let Some(last) = lines.last_mut() {
            last.wraps = false;
        }
        self.parts.push(Fragment::new(at, size, Shown::Text(Lines { lines, ..self.whole.clone() })));
    }
}

/// Whether anything shows of `range` of `text`: a letter, or a line or a ground under a space.
fn shows(text: &Text, range: &Range<usize>) -> bool {
    let over = |other: &Range<usize>| other.start.max(range.start) < other.end.min(range.end);
    let is_unlined = |link: &Range<usize>| {
        text.styles().iter().any(|run| run.style.unlined && run.range.start <= link.start && over(&run.range))
    };
    text.content()[range.clone()].chars().any(|letter| !letter.is_whitespace())
        || text.styles().iter().any(|run| {
            let style = &run.style;
            over(&run.range) && (style.underline || style.strike || style.overline || style.background.is_some())
        })
        || text.links().iter().any(|link| over(&link.range) && !is_unlined(&link.range))
}
