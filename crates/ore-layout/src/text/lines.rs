//! Filling lines with a text's pieces, one after another from the top, and setting what is on each
//! at its place.

use std::ops::Range;
use std::rc::Rc;

use ore_core::document::{Block, Border, Overflow, Side, Sides, Split, VerticalAlign};

use super::parts::{Held, parts};
use super::pieces::{Kind, Piece, Pieces, Rise, Run, advance, fitting};
use crate::boxes::{Edges, Size, Want};
use crate::engine::{Engine, Laid, NEAR, Room, Setting};
use crate::floats::Beside;
use crate::placed::Placed;
use crate::thing::Thing;
use crate::{Boxed, Fragment, Line, Lines, Shown, Slot};

impl<'d> Engine<'d, '_> {
    /// The text `block` is, in lines in `room`, round the boxes set to a side `beside` it.
    pub fn text(&self, block: &'d Block, room: Room, setting: Setting, beside: &mut Beside<'_>) -> Laid<'d> {
        let Some(text) = block.text() else { return Laid::default() };
        let setter = Setter {
            engine: self,
            set: self.pieces(block, text),
            room,
            setting,
            standing: vec![None; text.atoms().len()],
            open: Vec::new(),
            boxes: Vec::new(),
            lines: Vec::new(),
            held: Vec::new(),
            laid: Laid::default(),
        };
        setter.set(beside)
    }
}

/// A block of text being set in lines.
struct Setter<'e, 'd, 'm> {
    engine: &'e Engine<'d, 'm>,
    set: Rc<Pieces<'d>>,
    room: Room,
    setting: Setting,
    /// The pictures and boxes standing among its words, laid out once each is met.
    standing: Vec<Option<Standing<'d>>>,
    /// The boxes round stretches of it open where the next line starts.
    open: Vec<Opened>,
    /// Those drawn, each with its place in the text's list: an outer one before those inside it.
    boxes: Vec<(usize, Fragment<'d>)>,
    lines: Vec<Line>,
    /// What stands on them.
    held: Vec<Held<'d>>,
    laid: Laid<'d>,
}

/// A picture or a box that stands in a line.
#[derive(Clone, Debug)]
struct Standing<'d> {
    laid: Laid<'d>,
    /// How large it is with its margins, and those.
    outer: [f32; 2],
    margin: Sides<f32>,
    /// How far below its outer top its baseline is.
    baseline: f32,
}

/// A box round a stretch of the text, open on the line being set.
#[derive(Clone, Copy, Debug)]
struct Opened {
    index: usize,
    left: f32,
    /// Whether it starts on this line.
    starts: bool,
}

/// Where a line starts: before a piece, or, where a word is longer than its line, at a byte in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Cursor {
    piece: usize,
    byte: Option<usize>,
}

/// A line filled with pieces, from one place to the next.
#[derive(Debug)]
struct Filled<'d> {
    from: Cursor,
    to: Cursor,
    /// Whether it is full, rather than ending where the text or a line break does.
    is_full: bool,
    /// Whether anything stands on it.
    holds: bool,
    /// As far as the last thing on it that isn't a space.
    width: f32,
    /// Between what it stands, across the block.
    open: [f32; 2],
    /// The boxes set to a side on it, where they stand, and those that wait for the line to end.
    floats: Vec<(Laid<'d>, [f32; 2])>,
    waiting: Vec<usize>,
    /// The boxes placed from where they would stand on it.
    placed: Vec<Placed<'d>>,
}

/// The last place a line may end, should what comes next not fit on it.
struct Stop {
    to: Cursor,
    width: f32,
    open: [f32; 2],
    /// How much of the rest is before it.
    floats: usize,
    standing: usize,
    waiting: usize,
    placed: usize,
}

/// Where a picture or a box stands down its line.
enum Stands {
    /// By the line's baseline.
    On(Rise),
    Top(f32),
    Bottom(f32),
}

impl<'d> Setter<'_, 'd, '_> {
    fn set(mut self, beside: &mut Beside<'_>) -> Laid<'d> {
        let set = self.set.clone();
        let mut from = Cursor::default();
        let mut top = 0.0;
        while from.piece < set.pieces.len() {
            let first = set.text.indent().of(self.room.width) + self.setting.lead;
            let indent = if self.lines.is_empty() { first } else { 0.0 };
            let (mut filled, rise, at) = self.fill_line(from, top, indent, beside);
            from = filled.to;
            for (laid, at) in filled.floats.drain(..) {
                self.laid.add_aside(laid, at);
            }
            self.laid.placed.append(&mut filled.placed);
            if filled.holds || filled.to.piece < set.pieces.len() {
                self.set_line(&filled, rise, at, indent);
                top = at + rise.height();
            }
            for index in filled.waiting {
                if let Some((laid, at)) = self.set_aside(index, top, beside) {
                    self.laid.add_aside(laid, at);
                }
            }
        }
        self.finish(top)
    }

    /// Fills a line from `from`, `top` this far down or, where the boxes set to a side leave it no
    /// room there, below them: with how far it reaches, and its top.
    fn fill_line(&mut self, from: Cursor, top: f32, indent: f32, beside: &mut Beside<'_>) -> (Filled<'d>, Rise, f32) {
        let from = self.set_leading(from, top, beside);
        let mut top = top;
        let mut tall = self.set.base.line.height();
        let floats = beside.count();
        loop {
            let filled = self.fill(from, top, tall, indent, beside);
            let rise = self.rise(&filled);
            let room = |[from, to]: [f32; 2]| to - from - indent;
            // Below those that stood here before it: the ones named on it would go down with it.
            if self.is_narrow(filled.open)
                && filled.width > room(filled.open) + NEAR
                && let Some(next) = beside.next_of(floats, top)
            {
                top = next;
            } else if rise.height() > tall + NEAR
                && filled.width > room(beside.open(top, rise.height(), self.room.width)) + NEAR
            {
                tall = rise.height();
            } else {
                return (filled, rise, top);
            }
            beside.back_to(floats);
        }
    }

    /// Sets the boxes that go to a side named before anything else on the line from `from`, which
    /// stay at its `top` should what comes after them find no room there: where that starts.
    fn set_leading(&mut self, from: Cursor, top: f32, beside: &mut Beside<'_>) -> Cursor {
        let set = self.set.clone();
        let mut from = from;
        while let Some(Kind::Atom(index)) = set.pieces.get(from.piece).map(|piece| piece.kind)
            && let Some((laid, at)) = self.set_aside(index, top, beside)
        {
            self.laid.add_aside(laid, at);
            from.piece += 1;
        }
        from
    }

    /// Fills a line taken to be `tall`, `top` this far down.
    fn fill(&mut self, from: Cursor, top: f32, tall: f32, indent: f32, beside: &mut Beside<'_>) -> Filled<'d> {
        let set = self.set.clone();
        let gives = self.engine.gives;
        let count = beside.count();
        let open = beside.open(top, tall, self.room.width);
        let mut line = Filled {
            from,
            to: Cursor { piece: set.pieces.len(), byte: None },
            is_full: false,
            holds: false,
            width: 0.0,
            open,
            floats: Vec::new(),
            waiting: Vec::new(),
            placed: Vec::new(),
        };
        let mut free = open[1] - open[0] - indent;
        // As far as the line is filled, the spaces it may end in included.
        let mut width = 0.0;
        let mut stop: Option<Stop> = None;
        for (index, piece) in set.pieces.iter().enumerate().skip(from.piece) {
            if (piece.breaks || gives && piece.may_give) && line.holds {
                let here = Stop {
                    to: Cursor { piece: index, byte: None },
                    width: line.width,
                    open: line.open,
                    floats: line.floats.len(),
                    standing: beside.count(),
                    waiting: line.waiting.len(),
                    placed: line.placed.len(),
                };
                if line.width > free + NEAR {
                    return line.ended(here, beside);
                }
                stop = Some(here);
            }
            let start = from.byte.filter(|_| index == from.piece);
            let own = match piece.kind {
                Kind::End => {
                    line.to = Cursor { piece: index + 1, byte: None };
                    return line;
                }
                Kind::Space => {
                    width += piece.width;
                    continue;
                }
                Kind::Atom(index) => {
                    let look = set.text.atoms()[index].atom.look();
                    if look.is_placed() {
                        let thing = Thing::from(&set.text.atoms()[index].atom);
                        let at = [line.open[0] + indent + width, top];
                        line.placed.push(Placed { thing, at, setting: self.setting });
                        continue;
                    }
                    let outer = self.stand(index).map_or(0.0, |standing| standing.outer[0]);
                    if look.float.is_some() {
                        // Beside the line it is on where it fits there, or else under it.
                        if line.holds && line.width + outer > free + NEAR {
                            line.waiting.push(index);
                        } else if let Some(set) = self.set_aside(index, top, beside) {
                            line.floats.push(set);
                            line.open = beside.open(top, tall, self.room.width);
                            free = line.open[1] - line.open[0] - indent;
                        }
                        continue;
                    }
                    outer
                }
                // The rest of a word the last line had no room for may be many lines long itself.
                Kind::Word { .. } if start.is_some() => {
                    let (end, fits) = self.fitting(&set, piece, start, free - width + NEAR, true);
                    if end < piece.bytes.end { f32::INFINITY } else { fits }
                }
                Kind::Word { .. } | Kind::Open(_) | Kind::Close(_) => piece.width,
            };
            if width + own > free + NEAR {
                let splits =
                    matches!(piece.kind, Kind::Word { .. }) && set.runs[piece.run].style.split == Split::Letters;
                if let Some(stop) = stop.take().filter(|_| !splits) {
                    return line.ended(stop, beside);
                }
                // A word longer than its line goes on over the next, unless there is more room below
                // what stands beside this one.
                let is_narrow = beside.count() > count || self.is_narrow(open);
                let is_kept = matches!(piece.kind, Kind::Word { whole: true }) && !gives;
                if matches!(piece.kind, Kind::Word { .. }) && !is_kept && !is_narrow {
                    let first = start.unwrap_or(piece.bytes.start);
                    let (end, fits) = self.fitting(&set, piece, start, free - width + NEAR, !line.holds);
                    if end < piece.bytes.end {
                        line.to = Cursor { piece: index, byte: Some(end).filter(|end| *end > piece.bytes.start) };
                        line.width = if end > first { width + fits } else { line.width };
                        line.holds = true;
                        line.is_full = true;
                        return line;
                    }
                }
            }
            width += own;
            line.width = width;
            line.holds = true;
        }
        line
    }

    /// Whether the boxes set to a side leave a line that is `open` this far less than its block has.
    fn is_narrow(&self, [from, to]: [f32; 2]) -> bool {
        to - from < self.room.width - NEAR
    }

    /// How much of the word `piece` of `set` fits in `free`, from `start` in it, as [`fitting`] says.
    fn fitting(&self, set: &Pieces<'d>, piece: &Piece, start: Option<usize>, free: f32, least: bool) -> (usize, f32) {
        let bytes = start.unwrap_or(piece.bytes.start)..piece.bytes.end;
        fitting(self.engine.measure, set.text.content(), bytes, &set.runs[piece.run], free, least)
    }

    /// The picture or box `index` of the text, laid out.
    fn stand(&mut self, index: usize) -> Option<&Standing<'d>> {
        if self.standing[index].is_none() {
            let thing = Thing::from(&self.set.text.atoms()[index].atom);
            let look = thing.look();
            let margin = look.margin.map(|margin| margin.of(self.room.width));
            let free = self.room.width - margin.left - margin.right;
            let width = self.engine.width(thing, self.room, free, Want::Fit);
            let laid = self.engine.lay(thing, Size { width, height: None }, self.room, self.setting, None);
            let outer = [width + margin.left + margin.right, laid.size[1] + margin.top + margin.bottom];
            let line = laid.last.filter(|_| look.overflow == Overflow::Shows);
            let baseline = line.map_or(outer[1], |last| margin.top + last);
            self.standing[index] = Some(Standing { laid, outer, margin, baseline });
        }
        self.standing[index].as_ref()
    }

    /// Sets the box `index`, which goes to a side, no higher than `down`.
    fn set_aside(&mut self, index: usize, down: f32, beside: &mut Beside<'_>) -> Option<(Laid<'d>, [f32; 2])> {
        let look = self.set.text.atoms()[index].atom.look();
        let side = look.float?;
        let Standing { laid, outer, margin, .. } = self.stand(index)?.clone();
        let down = beside.below(look.clear, down);
        let [left, top] = beside.place(side, outer, down, self.room.width);
        Some((laid, [left + margin.left, top + margin.top]))
    }

    /// How far the line `filled` reaches above its baseline and below it.
    fn rise(&mut self, filled: &Filled<'d>) -> Rise {
        let set = self.set.clone();
        let mut rise = set.base.line;
        for open in &self.open {
            rise = rise.over(set.boxes[open.index].line);
        }
        let mut apart = Vec::new();
        for piece in &set.pieces[filled.pieces()] {
            match piece.kind {
                Kind::Word { .. } | Kind::Space | Kind::End => rise = rise.over(set.runs[piece.run].line),
                Kind::Open(index) => rise = rise.over(set.boxes[index].line),
                Kind::Atom(index) if set.text.atoms()[index].atom.look().flows() => match self.stands(index) {
                    Stands::On(own) => rise = rise.over(own),
                    stands => apart.push(stands),
                },
                Kind::Atom(_) | Kind::Close(_) => {}
            }
        }
        // What stands at the line's top or its bottom makes it only as tall as it lacks.
        for stands in apart {
            match stands {
                Stands::Top(height) => rise.below = rise.below.max(height - rise.above),
                Stands::Bottom(height) => rise.above = rise.above.max(height - rise.below),
                Stands::On(_) => {}
            }
        }
        rise
    }

    /// Where the picture or box `index` stands down its line.
    fn stands(&mut self, index: usize) -> Stands {
        let vertical = self.set.text.atoms()[index].atom.vertical().unwrap_or(VerticalAlign::Baseline);
        let Run { font, letters, line, x_height, .. } = self.set.base;
        let Some(standing) = self.stand(index) else { return Stands::Top(0.0) };
        let height = standing.outer[1];
        let own = Rise { above: standing.baseline, below: height - standing.baseline };
        Stands::On(match vertical {
            VerticalAlign::Baseline => own,
            VerticalAlign::Raised(up) => own.raised(up.of(line.height())),
            VerticalAlign::Sub => own.raised(-(font.size / 5.0 + 1.0)),
            VerticalAlign::Super => own.raised(font.size / 3.0 + 1.0),
            VerticalAlign::Middle => Rise { above: (height + x_height) / 2.0, below: (height - x_height) / 2.0 },
            VerticalAlign::Centered => Rise { above: height / 2.0, below: height / 2.0 },
            VerticalAlign::TextTop => Rise { above: letters.above, below: height - letters.above },
            VerticalAlign::TextBottom => Rise { above: height - letters.below, below: letters.below },
            VerticalAlign::Top => return Stands::Top(height),
            VerticalAlign::Bottom => return Stands::Bottom(height),
        })
    }

    /// Sets what is on the line `filled` at its place, its top `top` this far down.
    fn set_line(&mut self, filled: &Filled<'d>, rise: Rise, top: f32, indent: f32) {
        let set = self.set.clone();
        let pieces = &set.pieces[filled.pieces()];
        let is_reversed = self.setting.is_right_to_left();
        let [from, to] = if is_reversed {
            [filled.open[0], filled.open[1] - indent]
        } else {
            [filled.open[0] + indent, filled.open[1]]
        };
        let left_over = to - from - filled.width;
        // The spaces a line spread to both sides makes wider: not those it ends in.
        let last = pieces.iter().rposition(|piece| piece.kind != Kind::Space).map_or(0, |last| last + 1);
        let spaces: usize = pieces[..last].iter().map(|piece| piece.spaces).sum();
        let is_spread = self.setting.side() == Side::Both && filled.is_full && spaces > 0 && left_over > 0.0;
        let spread = if is_spread { left_over / spaces as f32 } else { 0.0 };
        let width = filled.width + spread * spaces as f32;
        let over = (to - from - width).max(0.0);
        let left = match self.setting.side() {
            Side::Center => from + over / 2.0,
            Side::Right => to - width,
            Side::Both if is_reversed => to - width,
            Side::Left | Side::Start | Side::Both => from,
        };
        let left = if is_reversed { left } else { left.max(from) };

        let baseline = top + rise.above;
        let line_box = Placement { left, width, baseline, is_reversed };
        let mut open: Vec<Opened> = std::mem::take(&mut self.open)
            .into_iter()
            .map(|open| Opened { left: 0.0, starts: false, ..open })
            .collect();
        let mut slots = Vec::new();
        let mut at = 0.0;
        for (n, piece) in pieces.iter().enumerate() {
            let is_first = n == 0;
            match piece.kind {
                Kind::Word { .. } => {
                    at += self.word_width(filled, n, is_first) + spread * piece.spaces as f32;
                }
                Kind::Space => at += piece.width + spread * piece.spaces as f32,
                Kind::End => {}
                Kind::Open(index) => {
                    let margin = set.text.boxes()[index].look.margin.left.of(0.0);
                    open.push(Opened { index, left: at + margin, starts: true });
                    push_slot(&mut slots, piece.bytes.start, piece.width);
                    at += piece.width;
                }
                Kind::Close(index) => {
                    let margin = set.text.boxes()[index].look.margin.right.of(0.0);
                    push_slot(&mut slots, piece.bytes.start, piece.width);
                    at += piece.width;
                    if let Some(place) = open.iter().rposition(|open| open.index == index) {
                        let opened = open.remove(place);
                        self.draw(opened, at - margin, true, &line_box);
                    }
                }
                Kind::Atom(index) if set.text.atoms()[index].atom.look().flows() => {
                    let stands = self.stands(index);
                    let Some(standing) = self.standing[index].take() else { continue };
                    let height = standing.outer[1];
                    let down = match stands {
                        Stands::On(own) => baseline - own.above,
                        Stands::Top(_) => top,
                        Stands::Bottom(_) => top + rise.height() - height,
                    };
                    let outer = standing.outer[0];
                    let mut held = Laid::default();
                    let from = line_box.from(at, outer);
                    held.add_aside(standing.laid, [from + standing.margin.left, down + standing.margin.top]);
                    self.laid.placed.append(&mut held.placed);
                    slots.push(Slot { at: piece.bytes.start, width: outer });
                    self.held.push(Held {
                        line: self.lines.len(),
                        slot: slots.len() - 1,
                        along: [at, at + outer],
                        fragments: held.fragments,
                    });
                    at += outer;
                }
                Kind::Atom(_) => {}
            }
        }
        for opened in &open {
            self.draw(*opened, width, false, &line_box);
        }
        self.open = open;
        self.laid.first = self.laid.first.or(Some(baseline));
        self.laid.last = Some(baseline);
        self.lines.push(Line {
            range: self.bytes(filled),
            wraps: filled.is_full,
            left,
            width,
            top,
            baseline: rise.above,
            height: rise.height(),
            spread,
            slots,
        });
    }

    /// How wide the word that is the line's `n`-th piece is on it: what the line has of it.
    fn word_width(&self, filled: &Filled<'d>, n: usize, is_first: bool) -> f32 {
        let set = &self.set;
        let index = filled.from.piece + n;
        let piece = &set.pieces[index];
        let start = filled.from.byte.filter(|_| is_first);
        let end = filled.to.byte.filter(|_| index == filled.to.piece);
        if start.is_none() && end.is_none() {
            return piece.width;
        }
        let bytes = start.unwrap_or(piece.bytes.start)..end.unwrap_or(piece.bytes.end);
        advance(self.engine.measure, set.text.content(), bytes, &set.runs[piece.run])
    }

    /// Draws the part of a box round a stretch that is on a line, from where it opened to `right`.
    fn draw(&mut self, opened: Opened, right: f32, ends: bool, line: &Placement) {
        let set = &self.set;
        let boxed = &set.text.boxes()[opened.index];
        if !boxed.look.paints() {
            return;
        }
        let edges = Edges::of(&boxed.look, 0.0);
        let letters = set.boxes[opened.index].letters;
        let width = (right - opened.left).max(0.0);
        let at = [line.from(opened.left, width), line.baseline - letters.above - edges.top()];
        let size = [width, letters.height() + edges.down()];
        let [left, right] = if line.is_reversed { [ends, opened.starts] } else { [opened.starts, ends] };
        let ends = Sides { top: true, bottom: true, left, right };
        let mut border = boxed.look.border;
        for (side, is_own) in [(&mut border.left, left), (&mut border.right, right)] {
            if !is_own {
                *side = Border::default();
            }
        }
        let shown = Boxed { look: &boxed.look, border, ends, link: None, quoted: false, inside: Vec::new() };
        self.boxes.push((opened.index, Fragment::new(at, size, Shown::Box(shown))));
    }

    /// The letters on the line `filled`.
    fn bytes(&self, filled: &Filled<'d>) -> Range<usize> {
        let pieces = &self.set.pieces;
        let end = self.set.text.content().len();
        let at = |cursor: Cursor| {
            cursor.byte.unwrap_or_else(|| pieces.get(cursor.piece).map_or(end, |piece| piece.bytes.start))
        };
        let mut to = at(filled.to);
        if !filled.is_full
            && let Some(last) = filled.to.piece.checked_sub(1).and_then(|last| pieces.get(last))
            && last.kind == Kind::End
        {
            to = last.bytes.start;
        }
        let from = at(filled.from);
        from..to.max(from)
    }

    fn finish(mut self, height: f32) -> Laid<'d> {
        let set = &self.set;
        let size = [self.room.width, height];
        let mut laid = self.laid;
        self.boxes.sort_by_key(|(index, _)| *index);
        laid.fragments.extend(self.boxes.into_iter().map(|(_, boxed)| boxed));
        if !self.lines.is_empty() {
            let lines = Lines {
                text: set.text,
                face: set.face,
                apart: false,
                right_to_left: self.setting.is_right_to_left(),
                lines: self.lines,
            };
            laid.fragments.extend(parts(lines, self.held, size));
        }
        Laid { size, ..laid }
    }
}

impl<'d> Filled<'d> {
    /// The pieces on it, the first and the last perhaps in part.
    fn pieces(&self) -> Range<usize> {
        self.from.piece..self.to.piece + usize::from(self.to.byte.is_some())
    }

    /// This line, full, ended at `stop`.
    fn ended(mut self, stop: Stop, beside: &mut Beside<'_>) -> Self {
        beside.back_to(stop.standing);
        self.floats.truncate(stop.floats);
        self.waiting.truncate(stop.waiting);
        self.placed.truncate(stop.placed);
        Self { to: stop.to, width: stop.width, open: stop.open, is_full: true, ..self }
    }
}

/// Where a line stands in its block.
struct Placement {
    left: f32,
    width: f32,
    baseline: f32,
    is_reversed: bool,
}

impl Placement {
    /// Where something `width` wide starts across the block, `at` this far along the line.
    fn from(&self, at: f32, width: f32) -> f32 {
        self.left + if self.is_reversed { self.width - at - width } else { at }
    }
}

/// Adds the room of something in a line, where it takes any.
fn push_slot(slots: &mut Vec<Slot>, at: usize, width: f32) {
    if width != 0.0 {
        slots.push(Slot { at, width });
    }
}
