//! What a page shows and where, as a list: read from a browser's reference, or taken from a layout
//! by the same rules (`scripts/layout-reference/page.js`).

use std::fmt;

use ore_core::document::{Border, Case, Color, Look, Overflow, Style, Text, Weight};
use ore_layout::{Boxed, Fragment, Layout, Line, Lines, Shown as Drawn};

use crate::metrics;

/// A page's size, and everything it shows.
#[derive(Debug, Default)]
pub struct Shown {
    pub size: [f32; 2],
    pub things: Vec<Thing>,
}

/// One thing on a page.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub kind: Kind,
    /// Of text its left, baseline, width and size; of a box or a picture its left, top, width and
    /// height.
    pub place: [f32; 4],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Letters of one size in a row, with its words.
    Text(String),
    Box,
    Image,
}

impl fmt::Display for Thing {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &self.kind {
            Kind::Text(words) => write!(f, "text \"{words}\"")?,
            Kind::Box => write!(f, "box")?,
            Kind::Image => write!(f, "image")?,
        }
        let [left, top, width, last] = self.place.map(|length| (length * 100.0).round() / 100.0);
        write!(f, " {left} {top} {width} {last}")
    }
}

impl Shown {
    /// The things a reference lists, or the line that isn't one.
    pub fn read(reference: &str) -> Result<Self, &str> {
        let mut shown = Self::default();
        for line in reference.lines() {
            let mut parts = line.splitn(6, ' ');
            let kind = parts.next().unwrap_or_default();
            let mut number = || parts.next().and_then(|part| part.parse::<f32>().ok()).ok_or(line);
            if kind == "page" {
                shown.size = [number()?, number()?];
                continue;
            }
            let place = [number()?, number()?, number()?, number()?];
            let words = parts.next().and_then(|rest| rest.strip_prefix('"')?.strip_suffix('"'));
            let kind = match (kind, words) {
                ("text", Some(words)) => Kind::Text(words.replace("\\\"", "\"")),
                ("box", None) => Kind::Box,
                ("image", None) => Kind::Image,
                _ => return Err(line),
            };
            shown.things.push(Thing { kind, place });
        }
        Ok(shown)
    }

    /// What `layout` shows.
    pub fn of(layout: &Layout) -> Self {
        let mut shown = Self { size: layout.size, things: Vec::new() };
        let everywhere = [f32::MIN, f32::MIN, f32::MAX, f32::MAX];
        layout.fragments.iter().for_each(|fragment| shown.add(fragment, [0.0; 2], everywhere));
        shown
    }

    /// Adds `fragment`, in a box whose left and top are `origin`, as far as `seen` (left, top, right
    /// and bottom) leaves anything of it.
    fn add(&mut self, fragment: &Fragment, origin: [f32; 2], seen: [f32; 4]) {
        let at = [origin[0] + fragment.at[0], origin[1] + fragment.at[1]];
        let place = [at[0], at[1], fragment.size[0], fragment.size[1]];
        match &fragment.shown {
            Drawn::Box(boxed) => {
                if boxed.look.opacity.0 == 0 {
                    return;
                }
                if is_painted(boxed) {
                    self.push(Kind::Box, place, seen);
                }
                let seen = if boxed.look.overflow == Overflow::Shows { seen } else { cut(place, seen) };
                boxed.inside.iter().for_each(|inner| self.add(inner, at, seen));
            }
            Drawn::Text(lines) => lines.lines.iter().for_each(|line| self.add_line(lines, line, at, seen)),
            Drawn::Picture(picture) => {
                if picture.image.look.paints() {
                    self.push(Kind::Box, place, seen);
                }
                let [left, top, width, height] = picture.content;
                // One a pixel or two across only holds room.
                if width > 2.0 && height > 2.0 {
                    self.push(Kind::Image, [at[0] + left, at[1] + top, width, height], seen);
                }
            }
            Drawn::Rule => self.push(Kind::Box, place, seen),
            Drawn::QuoteLine | Drawn::Marker(_) | Drawn::Edge(_) => {}
        }
    }

    /// Adds the words of `line`, of a text whose left and top are `at`.
    fn add_line(&mut self, lines: &Lines, line: &Line, at: [f32; 2], seen: [f32; 4]) {
        let content = lines.text.content();
        let baseline = at[1] + line.top + line.baseline;
        let mut right = at[0] + line.left;
        let mut slots = line.slots.iter().peekable();
        let mut run: Option<Run> = None;
        let mut mark: Option<(Color, Run)> = None;
        let mut starts_word = true;
        for (offset, letter) in content[line.range.clone()].char_indices() {
            let offset = line.range.start + offset;
            while let Some(slot) = slots.next_if(|slot| slot.at <= offset) {
                right += slot.width;
                if slot.width.abs() > 0.05 && !lines.right_to_left {
                    self.push_run(run.take(), seen);
                    self.push_mark(mark.take(), seen);
                }
            }
            let style = style_at(lines.text, offset);
            let font = lines.font(&style);
            let (size, bold) = (font.size, font.weight >= Weight::SEMIBOLD);
            let mut width = metrics::width(cased(letter, style.case, starts_word), bold) * size;
            starts_word = letter.is_whitespace();
            if width > 0.0 {
                width += style.tracking.get();
            }
            if matches!(letter, ' ' | '\u{a0}') {
                width += style.spacing.get() + line.spread;
            }
            let stands = Run::new(letter, right, width, baseline - style.raised.get(), size);
            right += width;
            match run.as_mut() {
                Some(run) if run.goes_on(&stands) => run.join(&stands),
                _ => self.push_run(run.replace(stands.clone()), seen),
            }
            match (mark.as_mut(), style.background.filter(|fill| !fill.is_clear())) {
                (Some((fill, run)), Some(next)) if *fill == next && run.goes_on(&stands) => run.join(&stands),
                (_, next) => self.push_mark(std::mem::replace(&mut mark, next.map(|fill| (fill, stands))), seen),
            }
        }
        if let Some(run) = run.as_mut().filter(|_| lines.right_to_left) {
            // Its words stand in another order than they are written in.
            run.first = at[0] + line.left;
            run.last = run.first + line.width;
        }
        self.push_run(run, seen);
        self.push_mark(mark, seen);
    }

    fn push_run(&mut self, run: Option<Run>, seen: [f32; 4]) {
        let Some(run) = run.filter(|run| run.last > run.first) else {
            return;
        };
        let [above, below] = metrics::reach(run.size);
        let place = [run.first, run.baseline - above, run.last - run.first, above + below];
        if is_seen(place, seen) {
            let words = run.words.split_whitespace().collect::<Vec<_>>().join(" ");
            let place = [run.first, run.baseline, run.last - run.first, run.size];
            self.things.push(Thing { kind: Kind::Text(words), place });
        }
    }

    /// What is painted behind a run of letters: a box, as a browser has it.
    fn push_mark(&mut self, mark: Option<(Color, Run)>, seen: [f32; 4]) {
        if let Some((_, run)) = mark {
            let [above, below] = metrics::reach(run.size);
            self.push(Kind::Box, [run.left, run.baseline - above, run.right - run.left, above + below], seen);
        }
    }

    fn push(&mut self, kind: Kind, place: [f32; 4], seen: [f32; 4]) {
        if is_seen(place, seen) {
            self.things.push(Thing { kind, place });
        }
    }
}

/// Letters in a row: from the first to the last, the spaces at its ends counted and not.
#[derive(Clone)]
struct Run {
    words: String,
    left: f32,
    right: f32,
    first: f32,
    last: f32,
    baseline: f32,
    size: f32,
}

impl Run {
    fn new(letter: char, left: f32, width: f32, baseline: f32, size: f32) -> Self {
        let right = left + width;
        let (first, last) = if letter.is_whitespace() { (f32::MAX, f32::MIN) } else { (left, right) };
        Self { words: letter.into(), left, right, first, last, baseline, size }
    }

    fn goes_on(&self, next: &Self) -> bool {
        self.size == next.size && (self.baseline - next.baseline).abs() < 0.02
    }

    fn join(&mut self, next: &Self) {
        self.words.push_str(&next.words);
        self.right = next.right;
        self.first = self.first.min(next.first);
        self.last = self.last.max(next.last);
    }
}

/// How the letter at `offset` of `text` is set.
fn style_at(text: &Text, offset: usize) -> Style {
    let run = text.styles().iter().rfind(|styled| styled.range.contains(&offset));
    run.map_or_else(Style::default, |run| run.style)
}

/// `letter` as it is drawn, first in its word or not.
fn cased(letter: char, case: Option<Case>, starts_word: bool) -> char {
    match case {
        Some(Case::Upper) => letter.to_uppercase().next().unwrap_or(letter),
        Some(Case::Lower) => letter.to_lowercase().next().unwrap_or(letter),
        Some(Case::Words) if starts_word => letter.to_uppercase().next().unwrap_or(letter),
        Some(Case::Words) | None => letter,
    }
}

/// Whether anything of a box is drawn.
fn is_painted(boxed: &Boxed) -> bool {
    boxed.border.to_array().into_iter().any(Border::shows) || is_filled(boxed.look)
}

/// Whether a box paints anything besides its frame.
fn is_filled(look: &Look) -> bool {
    look.fill.is_some_and(|fill| !fill.is_clear()) || !look.layers.is_empty() || !look.shadows.is_empty()
}

/// What is left of `seen` inside a box at `place`.
fn cut([left, top, width, height]: [f32; 4], seen: [f32; 4]) -> [f32; 4] {
    [seen[0].max(left), seen[1].max(top), seen[2].min(left + width), seen[3].min(top + height)]
}

fn is_seen(place: [f32; 4], seen: [f32; 4]) -> bool {
    let [left, top, right, bottom] = cut(place, seen);
    right - left > 0.01 && bottom - top > 0.01
}
