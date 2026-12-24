//! Panes side by side, as many as there are: each a share of the width, none narrower than it may
//! be, a [`Seam`] between every two: a gap the window shows through, or a line where they are of
//! one surface. The person drags a seam to share the width anew between the two panes it parts,
//! and carries a pane by its grip past its neighbours, which step aside for it. A pane comes and
//! goes with the room it takes ([`passage`]), so that none ever lies over another.
//!
//! The widget knows how the width is shared and who lies where; what a pane shows, and the frame
//! it shows it in, are the host's.

use std::rc::Rc;

use rune::{
    Color, Cursor, Direction, Drag, Edge, Effect, El, MotionIntent, Orientation, Phase, Transition, Tx, el, memo, row,
};

use crate::space;
use crate::surface::LINE;

/// The gap between two panes, which the person drags: as wide as the panes lie in from the
/// window's edge, so the window shows evenly round each.
pub const GAP: f32 = space::SM;
/// How wide a seam takes the pointer: a gap's width, a line's lying half over each pane, so it is
/// as easy to take hold of.
const GRAB: f32 = GAP;
/// How much of its neighbours' way a pane in the middle waits out before it shows, and shows no
/// more on its own way out.
const CLEARED: f32 = 0.5;
/// How far an assistive technology's step moves a gap, as a share of the width.
const STEP: f32 = 0.02;
/// What shows in a gap while the pointer is on it, to say it can be dragged: how wide and how tall.
const HANDLE: [f32; 2] = [space::XS, 4.0 * space::GRID];
/// Where a seam paints among the row's parts: over the panes, which a line lies half over each of,
/// and so takes the pointer before them. Within the row alone, never over what floats on the
/// window, such as a dialog.
const SEAM_ORDER: i16 = 1;
/// Where a carried pane paints among the row's parts: over its neighbours and the seams it passes.
const CARRIED_ORDER: i16 = 2;

/// What lies between two panes side by side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seam {
    /// A [`GAP`] the window shows through, each pane a surface of its own.
    Gap,
    /// A hairline in this colour, the panes one surface either side of it.
    Line(Color),
}

impl Seam {
    /// How much of the row's width it takes.
    pub fn width(self) -> f32 {
        match self {
            Self::Gap => GAP,
            Self::Line(_) => LINE,
        }
    }
}

/// One pane as the row lays it out.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    /// Its key among the row's panes, which stays with it as it moves.
    pub key: String,
    /// Its share of the width, against the others'.
    pub share: f32,
    /// The narrowest it gets, in points, while the row has room for every pane's least.
    pub least: f32,
    /// Whether it came into the row while that showed: it then moves in beside the others, where
    /// one that came with the row is simply there.
    pub joined: bool,
}

/// A pane carried along the row by its grip.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Carry {
    /// None is.
    #[default]
    Resting,
    /// The pane at `from` is, `by` points from where it lay, over the place of the one at `over`.
    Carried { from: usize, by: f32, over: usize },
}

impl Carry {
    /// How far the pane at `index` is drawn from where it lies: the carried one with the pointer,
    /// those it has passed a carried pane's width, and the seam after it, out of its way.
    fn offset(self, index: usize, widths: &[f32], seam: f32) -> f32 {
        let Self::Carried { from, by, over } = self else { return 0.0 };
        let aside = widths.get(from).copied().unwrap_or(0.0) + seam;
        if index == from {
            by
        } else if (from + 1..=over).contains(&index) {
            -aside
        } else if (over..from).contains(&index) {
            aside
        } else {
            0.0
        }
    }
}

/// Panes side by side: `Panes::new("workspace", "tab-1", specs, Seam::Gap)`, then each pane's
/// [`grip`](Panes::grip) for its header, then [`build`](Panes::build) with what they show.
pub struct Panes {
    key: String,
    set: String,
    specs: Vec<Spec>,
    seam: Seam,
    lane: Lane,
}

impl Panes {
    /// `specs` in the order they lie, `seam` between every two, in the row called `key`: the seam
    /// after the pane at `i` is `{key}-divider-{i}`. They are the panes of `set`: those of another
    /// take their place at once, rather than come in beside them.
    pub fn new(key: impl Into<String>, set: impl Into<String>, specs: Vec<Spec>, seam: Seam) -> Self {
        let (key, set) = (key.into(), set.into());
        let seams = seam.width() * specs.len().saturating_sub(1) as f32;
        let room = memo::layout_with(&key, |rect| rect[2]).map(|width| (width - seams).max(0.0));
        let lane = Lane::new(&specs, room, seam.width());
        Self { key, set, specs, seam, lane }
    }

    /// `handle` as the grip of the pane at `index`: dragged, it carries the pane along the row in
    /// the host's `carry`, and let go past a neighbour hands the host where the pane came `from`
    /// and where it goes `to`. Assistive technology moves the pane a place at a time.
    pub fn grip<S: 'static>(
        &self,
        index: usize,
        handle: El,
        carry: fn(&mut S) -> &mut Carry,
        moved: impl Fn(&mut S, usize, usize) + 'static,
    ) -> El {
        let (lane, count) = (self.lane.clone(), self.specs.len());
        let moved = Rc::new(moved);
        let stepped = Rc::clone(&moved);
        handle
            .cursor(Cursor::Grab)
            .on_drag(move |s: &mut S, drag: &mut Drag, tx: &mut Tx| match drag.phase {
                Phase::Down => tx.live_only(),
                Phase::Move => {
                    // The panes it passes step aside on their springs; it stays with the pointer.
                    tx.animated();
                    let by = along(drag);
                    *carry(s) = Carry::Carried { from: index, by, over: lane.over(index, by) };
                }
                Phase::Up => {
                    let left = std::mem::take(carry(s));
                    if let Carry::Carried { from, over, .. } = left
                        && from != over
                        && !drag.cancelled()
                    {
                        moved(s, from, over);
                    }
                }
            })
            .on_step(move |s: &mut S, steps: i32, tx: &mut Tx| {
                let to = if steps < 0 { index.checked_sub(1) } else { Some(index + 1).filter(|to| *to < count) };
                match to {
                    Some(to) => stepped(s, index, to),
                    None => tx.live_only(),
                }
            })
    }

    /// The row: each pane's slot holding what `contents` has for it, in the same order, and
    /// between every two the seam that shares the width anew, handed to `shared` as every pane's
    /// share. The pane `carry` carries lies over the others, with the pointer. `handle` is the
    /// colour of what shows on a seam under the pointer.
    pub fn build<S: 'static>(
        self,
        carry: Carry,
        contents: Vec<El>,
        handle: Color,
        shared: impl Fn(&mut S, &[f32]) + 'static,
    ) -> El {
        let Self { key, set, specs, seam, lane } = self;
        let shared = Rc::new(shared);
        let last = specs.len().saturating_sub(1);
        let mut lined = row().key(set).w_full().h_full().min_w(0.0).min_h(0.0).transition(Transition::none());
        for (index, (spec, content)) in specs.into_iter().zip(contents).enumerate() {
            let carried = matches!(carry, Carry::Carried { from, .. } if from == index);
            let line = line(seam, index, &spec.key);
            let slot = el()
                .key(spec.key)
                .grow(lane.shares[index])
                .flex_basis(0.0)
                .min_w(0.0)
                .min_h(0.0)
                .h_full()
                .offset(carry.offset(index, &lane.widths(), seam.width()), 0.0)
                .transition(if spec.joined { passage(index, last) } else { departure(passage(index, last)) })
                .child(content.w_full().h_full().min_w(0.0).min_h(0.0))
                .children(line);
            let slot = if carried { slot.paint_order(CARRIED_ORDER).offset_motion(rune::Anim::INSTANT) } else { slot };
            lined = lined.child(slot);
            if index < last {
                lined = lined.child(divider(&key, index, seam, lane.clone(), handle, Rc::clone(&shared)));
            }
        }
        el().key(key).w_full().h_full().min_w(0.0).min_h(0.0).child(lined)
    }
}

/// How the pane at `index` of a row ending at `last` comes and goes. One at an end moves past it,
/// its neighbours' edges with it. One between two others shows once they have made room for it,
/// and its room closes behind it. Under Reduce Motion Rune plays only the fade.
fn passage(index: usize, last: usize) -> Transition {
    if last == 0 {
        Transition::opacity()
    } else if index == last {
        Transition::move_edge(Edge::Trailing)
    } else if index == 0 {
        Transition::move_edge(Edge::Leading)
    } else {
        let mut fade = Transition::opacity().hold_layout();
        fade.insertion.opacity_window = (CLEARED, 1.0);
        fade.removal.opacity_window = (CLEARED, 1.0);
        fade
    }
}

/// `passage` for the way out alone.
fn departure(passage: Transition) -> Transition {
    Transition { insertion: Effect::IDENTITY, ..passage }
}

/// The line `seam` draws before the pane `key` at `index`, in the room the seam takes. It is the
/// pane's own, so it comes, goes and is carried with the pane it parts from the one before.
fn line(seam: Seam, index: usize, key: &str) -> Option<El> {
    let Seam::Line(color) = seam else { return None };
    let line = el().key(format!("{key}-line")).w(LINE).h_full().fill(color);
    (index > 0).then(|| line.pin(Some(-LINE), Some(0.0), None, Some(0.0)))
}

/// What takes the pointer on the seam after the pane at `index`, `handle` showing under it, and
/// assistive technology. A line takes the pointer as wide as a gap would, half over the pane
/// either side, painted over both so they leave it the pointer.
fn divider<S: 'static>(
    key: &str,
    index: usize,
    seam: Seam,
    lane: Lane,
    handle: Color,
    shared: Rc<impl Fn(&mut S, &[f32]) + 'static>,
) -> El {
    let (least, most) = lane.bounds(index);
    let (share, room) = (lane.shares[index], lane.room.unwrap_or(1.0));
    // Hands the shares on when `to` moves the gap, and has nothing rebuilt when it doesn't.
    let set = move |s: &mut S, to: f32, tx: &mut Tx| {
        if (to - share).abs() <= f32::EPSILON {
            return tx.live_only();
        }
        shared(s, &lane.with(index, to));
    };
    let set = Rc::new(set);
    let (dragged, stepped) = (Rc::clone(&set), Rc::clone(&set));
    let key = format!("{key}-divider-{index}");
    let past = (GRAB - seam.width()) / 2.0;
    let mark = el().key(format!("{key}-handle")).size(HANDLE[0], HANDLE[1]).radius(HANDLE[0] / 2.0);
    el().key(key)
        .w(GRAB)
        .h_full()
        .ml(-past)
        .mr(-past)
        .paint_order(SEAM_ORDER)
        .role("separator")
        .orientation(Orientation::Vertical)
        .label("Resize panes")
        .range_value(f64::from(share), f64::from(least), f64::from(most))
        .range_step(f64::from(STEP))
        .cursor(Cursor::ResizeEw)
        .fill(Color::TRANSPARENT)
        .center()
        .hover_group_pointer()
        .child(mark.group_fill(handle))
        // Nothing to see comes or goes with it.
        .transition(Transition::none())
        .motion_intent(MotionIntent::CUT)
        .on_drag(move |s: &mut S, drag: &mut Drag, tx: &mut Tx| match drag.phase {
            Phase::Down => {
                drag.data = share;
                tx.live_only();
            }
            Phase::Move => {
                tx.instant();
                dragged(s, (drag.data + along(drag) / room).clamp(least, most), tx);
            }
            Phase::Up if drag.cancelled() => dragged(s, drag.data, tx),
            Phase::Up => tx.live_only(),
        })
        .on_step(move |s: &mut S, steps: i32, tx: &mut Tx| {
            stepped(s, (share + steps as f32 * STEP).clamp(least, most), tx);
        })
        .on_set_value(move |s: &mut S, value: f64, tx: &mut Tx| set(s, (value as f32).clamp(least, most), tx))
        // Assistive technology steps it; Tab passes it by.
        .focusable(false)
}

/// How far `drag` went along the row: the other way where text runs right to left.
fn along(drag: &Drag) -> f32 {
    if drag.direction() == Direction::Rtl { -drag.dx } else { drag.dx }
}

/// How the width is shared out: each pane's share as drawn, all of them one between them.
#[derive(Clone, Debug, PartialEq)]
struct Lane {
    shares: Vec<f32>,
    /// The narrowest each may be, in points.
    least: Vec<f32>,
    /// Points for the panes, the seams taken off; none before the row is first laid out.
    room: Option<f32>,
    /// How wide each seam between two panes is.
    seam: f32,
}

impl Lane {
    /// The shares `specs` ask for, those that would leave a pane under its least made up from the
    /// others'. Where the room can't hold every pane's least, it is shared in proportion to them.
    fn new(specs: &[Spec], room: Option<f32>, seam: f32) -> Self {
        let points = |value: f32| if value.is_finite() { value.max(0.0) } else { 0.0 };
        let least: Vec<f32> = specs.iter().map(|spec| points(spec.least)).collect();
        let asked = whole(specs.iter().map(|spec| points(spec.share)).collect());
        let room = room.filter(|room| *room > 0.0);
        let shares = match room {
            None => asked,
            Some(room) if least.iter().sum::<f32>() >= room => whole(least.clone()),
            Some(room) => settle(&asked, &least.iter().map(|least| least / room).collect::<Vec<_>>()),
        };
        Self { shares, least, room, seam }
    }

    /// How wide each pane is drawn, in points; nothing before the row is first laid out.
    fn widths(&self) -> Vec<f32> {
        let room = self.room.unwrap_or(0.0);
        self.shares.iter().map(|share| share * room).collect()
    }

    /// The least and the most the pane at `index` may take of what it and the next have between
    /// them.
    fn bounds(&self, index: usize) -> (f32, f32) {
        let both = self.shares[index] + self.shares[index + 1];
        let Some(room) = self.room else { return (0.0, both) };
        let (least, most) = (self.least[index] / room, both - self.least[index + 1] / room);
        if least <= most { (least, most) } else { (self.shares[index], self.shares[index]) }
    }

    /// Every pane's share with the one at `index` taking `share`, the next making up for it.
    fn with(&self, index: usize, share: f32) -> Vec<f32> {
        let mut shares = self.shares.clone();
        shares[index + 1] += shares[index] - share;
        shares[index] = share;
        shares
    }

    /// Whose place the pane at `from` is over, carried `by` points: the furthest whose middle its
    /// own has passed.
    fn over(&self, from: usize, by: f32) -> usize {
        let widths = self.widths();
        let middle = |index: usize| {
            let before: f32 = widths[..index].iter().map(|width| width + self.seam).sum();
            before + widths[index] / 2.0
        };
        let at = middle(from) + by;
        let ahead = (from + 1..widths.len()).take_while(|&index| at > middle(index)).last();
        let behind = (0..from).rev().take_while(|&index| at < middle(index)).last();
        ahead.or(behind).unwrap_or(from)
    }
}

/// `parts` scaled to be one between them; equal where they come to nothing.
fn whole(parts: Vec<f32>) -> Vec<f32> {
    let sum: f32 = parts.iter().sum();
    let even = 1.0 / parts.len().max(1) as f32;
    parts.into_iter().map(|part| if sum > 0.0 { part / sum } else { even }).collect()
}

/// `asked`, each raised to its `least`, the rest sharing what that leaves as they asked to. The
/// leasts come to less than one between them.
fn settle(asked: &[f32], least: &[f32]) -> Vec<f32> {
    let mut held = vec![false; asked.len()];
    loop {
        let kept: f32 = least.iter().zip(&held).filter(|(_, held)| **held).map(|(least, _)| least).sum();
        let free: f32 = asked.iter().zip(&held).filter(|(_, held)| !**held).map(|(asked, _)| asked).sum();
        let open = held.iter().filter(|held| !**held).count().max(1) as f32;
        let share = |index: usize| match held[index] {
            true => least[index],
            false if free > 0.0 => asked[index] / free * (1.0 - kept),
            false => (1.0 - kept) / open,
        };
        let shares: Vec<f32> = (0..asked.len()).map(share).collect();
        let short = (0..asked.len()).filter(|&index| !held[index] && shares[index] < least[index]);
        let short: Vec<usize> = short.collect();
        if short.is_empty() {
            return shares;
        }
        short.into_iter().for_each(|index| held[index] = true);
    }
}

#[cfg(test)]
mod tests;
