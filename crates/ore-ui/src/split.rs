//! A pane and the detail of what is chosen in it, side by side: a list, and the stage its messages
//! open on. The two share the width at the ratio the person last dragged the edge between them
//! to, neither narrower than it may be.
//!
//! Nothing is drawn between them: each is told from the other by what it lies on, and the grip
//! that moves the edge lies unseen over it.
//!
//! Where there is no room for the two, the pane stands [alone](DetailSplit::alone), the element
//! it is beside its detail: what it holds keeps its place as the room comes and goes.

use std::rc::Rc;

use rune::{Color, Cursor, Direction, Drag, El, Orientation, Phase, Transition, Tx, el, memo, row};

/// The grip over the edge between the pane and the detail, which takes the pointer: wide enough to
/// catch easily.
const GRIP: f32 = 8.0;
/// How far an assistive technology's step moves the edge, as a share of the width.
const STEP: f32 = 0.02;

/// Binds the divider's grip to the host's state, given how the width is shared and the ratio
/// drawn.
type Bind = Box<dyn FnOnce(El, Share, f32) -> El>;

/// A pane and its detail beside it, sharing the width at `ratio`:
/// `DetailSplit::new("browser", s.ratio, list, detail).min_widths(280.0, 360.0)
/// .on_change(|s: &mut App, ratio| s.ratio = ratio).build()`.
pub struct DetailSplit {
    key: String,
    ratio: f32,
    pane: El,
    detail: El,
    min: [f32; 2],
    label: String,
    bind: Option<Bind>,
}

impl DetailSplit {
    /// `pane` with `detail` beside it taking what `ratio` (`0.0..=1.0`, the pane's share) leaves.
    /// `key` names the split; the grip over the edge between the two is `{key}-divider`.
    pub fn new(key: impl Into<String>, ratio: f32, pane: El, detail: El) -> Self {
        Self {
            key: key.into(),
            ratio: if ratio.is_finite() { ratio.clamp(0.0, 1.0) } else { 0.5 },
            pane,
            detail,
            min: [0.0; 2],
            label: "Resize panes".to_owned(),
            bind: None,
        }
    }

    /// `pane` with the whole width of the split `key` names, where there is no room for a detail
    /// beside it: the element it is in the split, so what it holds stays as it was.
    pub fn alone(key: impl Into<String>, pane: El) -> El {
        let key = key.into();
        row().key(key.as_str()).w_full().h_full().min_w(0.0).min_h(0.0).child(slot("split-pane", 1.0, pane))
    }

    /// The narrowest the pane and the detail get, in points. Where the window is too narrow for
    /// both, they share it in proportion to these.
    pub fn min_widths(mut self, pane: f32, detail: f32) -> Self {
        let points = |width: f32| if width.is_finite() { width.max(0.0) } else { 0.0 };
        self.min = [points(pane), points(detail)];
        self
    }

    /// What assistive technology calls the divider.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Hands the host the pane's new share as the person drags the divider, or steps it with
    /// assistive technology; a cancelled drag hands back the share it started from.
    pub fn on_change<S: 'static>(mut self, change: impl Fn(&mut S, f32) + 'static) -> Self {
        let change = Rc::new(change);
        self.bind = Some(Box::new(move |grip: El, share: Share, ratio: f32| {
            let (dragged, stepped, set) = (Rc::clone(&change), Rc::clone(&change), change);
            // Hands `next` on when it moves the divider, and has nothing rebuilt when it doesn't.
            let moved = move |next: f32, tx: &mut Tx| {
                let moves = (next - ratio).abs() > f32::EPSILON;
                if !moves {
                    tx.live_only();
                }
                moves
            };
            grip.on_drag(move |s: &mut S, drag: &mut Drag, tx: &mut Tx| match drag.phase {
                Phase::Down => {
                    drag.data = ratio;
                    tx.live_only();
                }
                Phase::Move => {
                    let next = share.dragged(drag.data, drag);
                    if moved(next, tx) {
                        tx.instant();
                        dragged(s, next);
                    }
                }
                Phase::Up => {
                    if drag.cancelled() && moved(drag.data, tx) {
                        dragged(s, drag.data);
                    } else {
                        tx.live_only();
                    }
                }
            })
            .on_step(move |s: &mut S, steps: i32, tx: &mut Tx| {
                let next = share.clamp(ratio + steps as f32 * STEP);
                if moved(next, tx) {
                    stepped(s, next);
                }
            })
            .on_set_value(move |s: &mut S, value: f64, tx: &mut Tx| {
                let next = share.clamp(value as f32);
                if moved(next, tx) {
                    set(s, next);
                }
            })
        }));
        self
    }

    /// The split: the pane's slot, then the detail's, and over the edge between them the grip.
    /// Each slot cuts off what it holds at its edges, so neither draws over the other, or past
    /// the split.
    pub fn build(self) -> El {
        let share = Share { room: memo::layout_with(&self.key, |rect| rect[2].max(0.0)), min: self.min };
        let ratio = share.clamp(self.ratio);
        let divider = Divider { key: self.key.clone(), label: self.label, share, ratio };
        row()
            .key(self.key.as_str())
            .w_full()
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .child(slot("split-pane", ratio, self.pane))
            .child(slot("split-detail", 1.0 - ratio, self.detail))
            .child(divider.build(self.bind))
    }
}

/// A slot of the split that grows by `grow` and shrinks as far as it must, holding `content`
/// across its whole width and cutting it off at its edges.
fn slot(key: &'static str, grow: f32, content: El) -> El {
    let slot = el().key(key).grow(grow).min_w(0.0).min_h(0.0).h_full().clip_soft(0.0);
    slot.child(content.w_full().h_full().min_w(0.0).min_h(0.0))
}

/// The edge between the pane and the detail, at `ratio` of the `share`d width: the grip over it
/// that takes the pointer and assistive technology.
struct Divider {
    key: String,
    label: String,
    share: Share,
    ratio: f32,
}

impl Divider {
    /// The grip, bound to the host's state, over both panes where they meet, so that the detail
    /// drawn after the pane doesn't take the half of it on its side.
    fn build(self, bind: Option<Bind>) -> El {
        let Divider { key, label, share, ratio } = self;
        let (least, most) = share.bounds();
        let mut grip = el()
            .key(format!("{key}-divider"))
            .pin(Some(-GRIP / 2.0), Some(0.0), Some(-GRIP / 2.0), Some(0.0))
            .role("separator")
            .orientation(Orientation::Vertical)
            .label(label)
            .range_value(f64::from(ratio), f64::from(least), f64::from(most))
            .range_step(f64::from(STEP))
            .cursor(Cursor::ResizeEw)
            .fill(Color::TRANSPARENT)
            .transition(Transition::none());
        if let Some(bind) = bind {
            grip = bind(grip, share, ratio);
        }
        // Assistive technology steps it; Tab passes it by.
        let grip = grip.focusable(false);

        let gap = |key: &'static str, grow: f32| el().key(key).grow(grow).min_w(0.0).h_full().a11y_hidden();
        row()
            .key("split-grip-row")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .transition(Transition::none())
            .child(gap("split-grip-before", ratio))
            .child(el().key("split-grip-at").w(0.0).h_full().child(grip))
            .child(gap("split-grip-after", 1.0 - ratio))
    }
}

/// How the width is shared out: what the two panes have between them, as the split was last laid
/// out, and the narrowest each may be.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Share {
    /// Points for the two panes; none before the split is first laid out.
    room: Option<f32>,
    /// The narrowest the pane and the detail may be.
    min: [f32; 2],
}

impl Share {
    /// The least and the most the pane's share may be: as narrow as it may be, and as wide as
    /// leaves the detail as narrow as it may be. Where the room can't hold both, the one share
    /// that divides it in proportion to their minimums. Anything, before the first layout.
    fn bounds(self) -> (f32, f32) {
        let Some(room) = self.room.filter(|room| *room > 0.0) else { return (0.0, 1.0) };
        let [pane, detail] = self.min;
        if pane + detail >= room {
            let shared = if pane + detail > 0.0 { pane / (pane + detail) } else { 0.5 };
            return (shared, shared);
        }
        (pane / room, 1.0 - detail / room)
    }

    /// `ratio`, kept within [`Share::bounds`].
    fn clamp(self, ratio: f32) -> f32 {
        let (least, most) = self.bounds();
        if ratio.is_finite() { ratio.clamp(least, most) } else { least }
    }

    /// Where `drag` leaves an edge that was at `from` when it was pressed: as far along as the
    /// pointer travelled, the other way where text runs right to left.
    fn dragged(self, from: f32, drag: &Drag) -> f32 {
        let Some(room) = self.room.filter(|room| *room > 0.0) else { return from };
        let travel = if drag.direction() == Direction::Rtl { -drag.dx } else { drag.dx };
        self.clamp(from + travel / room)
    }
}

#[cfg(test)]
mod tests;
