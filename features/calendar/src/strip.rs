//! Rows alike that go on without end, up and down, as the weeks of the month and the months of the
//! year do in Apple Calendar: scrolled by a wheel, a trackpad or the page's own glides, and at rest
//! on a whole row at the top. The page follows them ([`Strip::view`]'s `scrolled`), and they follow
//! the page where it goes by itself ([`Strip::glide`]).
//!
//! Each row has a number, whatever the page counts them from. Only those near the page are laid out
//! at a time, [`BLOCK`] by [`BLOCK`]: as the page comes to another block, the rows around it are laid
//! out in place of those now far, and as each is known by its key, those in sight stay where they
//! are, even mid-scroll.
//!
//! Fingers move the rows as far as they go, and Rune brings them to rest on the nearest. A wheel has
//! its turns added up and glides to the next whole row past them ([`Mover::turned`]), so the least
//! turn goes on a row, whether the wheel says little of it, as a Mac's does turned slowly, or says it
//! in many small parts, as a fine one does.

use std::borrow::Cow;
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use rune::{
    El, GrowthSpec, ScrollGlide, ScrollPos, ScrollSnapAlign, ScrollSnapType, ScrollSource, ScrollSpec, Tx, WheelCurve,
    WheelEvent, col,
};

/// How many rows lie between one change of the rows laid out and the next. The page is always in the
/// middle one of three blocks: at least so many rows to scroll through either way, ten pages of them.
/// Few enough that Rune takes in a new height of every row at once, as the window is resized: past
/// 256 rows it does those out of sight later, and the page would no longer be where they put it.
const BLOCK: i32 = 64;
/// How many rows past those in sight are built, either way, and how little is left of them once a
/// scroll has more built: these rows are large, so one, and another when half of it is left.
const BUILT_AHEAD: [f32; 2] = [1.0, 0.5];

/// The key of the rows together, in their viewport.
const ROWS: &str = "rows";
/// How little past a whole row the turns of a wheel may add up to and still be at it, as they round.
const ROUNDS: f32 = 0.001;

/// Where a strip is scrolled, and what scrolls it.
#[derive(Debug, Default)]
pub(crate) struct Scrolled {
    at: Cell<f32>,
    /// The page's top row, which may have come to another since the rows were last laid out: they are
    /// laid out around that one before they scroll again.
    top: Cell<i32>,
    mover: Cell<Mover>,
}

impl Scrolled {
    /// The row at the top, and how far it is scrolled past: 12.25 once a quarter of row 12 is.
    pub(crate) fn at(&self) -> f32 {
        self.at.get()
    }

    /// Whether it glides to a row it was sent to.
    fn glides(&self) -> bool {
        self.mover.get() != Mover::Fingers
    }

    /// The wheel turned `by` rows on, up when negative.
    /// - Returns: the row to glide to.
    fn turn(&self, by: f32) -> i32 {
        let (mover, to) = self.mover.get().turned(self.at(), by);
        self.mover.set(mover);
        to
    }

    /// The rows are scrolled `at` now, still gliding or not.
    fn moved(&self, at: f32, gliding: bool) {
        self.at.set(at);
        if !gliding {
            self.mover.set(Mover::Fingers);
        }
    }
}

/// What scrolls a strip.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Mover {
    /// The person's fingers, or nothing.
    #[default]
    Fingers,
    /// The page, to its own top row.
    Page,
    /// The wheel, whose turns since it last rested add up to row `aim`, `down` or up: to the next whole
    /// one past it.
    Wheel { aim: f32, down: bool },
}

impl Mover {
    /// What it is once the wheel turned `by` rows on, over rows scrolled `at`, and the row to glide to
    /// then: as far on as the turns add up to, a row at least.
    fn turned(self, at: f32, by: f32) -> (Self, i32) {
        let turns_down = by > 0.0;
        let from = match self {
            Self::Wheel { aim, down } if down == turns_down => aim,
            // Back from the row it was on its way to.
            Self::Wheel { aim, down } => past(aim, down) as f32,
            Self::Fingers | Self::Page => at,
        };
        let aim = from + by;
        (Self::Wheel { aim, down: turns_down }, past(aim, turns_down))
    }
}

/// The first whole row at `aim` or past it, `down` or up.
fn past(aim: f32, down: bool) -> i32 {
    if down { (aim - ROUNDS).ceil() as i32 } else { (aim + ROUNDS).floor() as i32 }
}

/// The rows laid out around `top`, the page's.
fn laid_out(top: i32) -> Range<i32> {
    let block = top.div_euclid(BLOCK) * BLOCK;
    block - BLOCK..block + 2 * BLOCK
}

/// The rows of a page, and which of them is at its top.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Strip {
    /// The viewport's key, which it is scrolled by.
    pub key: &'static str,
    /// Which rows these are, where the page can make them otherwise, weeks from another day or more
    /// months to a row: others open on their place at once, as a page does.
    pub made: String,
    /// How tall each row is.
    pub height: f32,
    /// How many of them fill the page.
    pub in_sight: i32,
    /// The row at the top of the page.
    pub top: i32,
    /// The row to open at: the top one, unless what the person looks at wouldn't show there.
    pub opening: i32,
}

impl Strip {
    /// Glides to the page's top row from where the rows are `scrolled`, as [`Self::view`] keeps it; from
    /// far away, the last of the way.
    pub(crate) fn glide(&self, scrolled: &Scrolled, tx: &mut Tx) {
        let (at, rows) = (scrolled.at(), laid_out(self.top));
        if at == self.top as f32 {
            return;
        }
        scrolled.mover.set(Mover::Page);
        if !rows.contains(&(at.floor() as i32)) {
            // None of the rows in sight stays laid out: the new ones come in from the end they are past.
            let past = (at - self.top as f32).signum() * rows.len() as f32 * self.height;
            tx.shift_scroll_ends(self.key, [0.0, past], [0.0, past]);
        }
        tx.scroll_to(self.key, 0.0, (self.top - rows.start) as f32 * self.height);
    }

    /// The rows in their viewport, row `n` keyed `key(n)` and drawn by `draw`. `scrolled` hears which
    /// row is at the top each time the person brings another there, for the page to follow, and says
    /// whether the window shows anything else for it than the rows; `kept` says at any time where they
    /// are.
    pub(crate) fn view<H: 'static>(
        &self,
        kept: Rc<Scrolled>,
        key: impl Fn(i32) -> String + 'static,
        draw: impl Fn(&H, i32) -> El + 'static,
        scrolled: impl Fn(&mut H, i32) -> bool + 'static,
    ) -> El {
        let (rows, height, top) = (laid_out(self.top), self.height, self.top);
        kept.top.set(top);
        let built_ahead = BUILT_AHEAD.map(|rows| rows / self.in_sight as f32);
        // By its path: rows made otherwise, on their way out, may hold one of the same key.
        let (opening, opens_on) = (self.opening, format!("{}/{ROWS}/{}", self.made, key(self.opening)));
        let first = rows.start;
        let scrolled = Rc::new(scrolled);
        let opened = Rc::clone(&scrolled);
        // It hears nothing itself, nor draws anything: Rune then scrolls it as it is drawn already,
        // instead of drawing every row in sight again for each step.
        let list = col()
            .key(ROWS)
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                rows.len(),
                height,
                move |_: &H, n| Cow::Owned(key(first + n as i32)),
                move |host: &H, n| draw(host, first + n as i32).h(height).scroll_snap_align(ScrollSnapAlign::Start),
            )
            .virtual_rows_version((&self.made, first))
            .virtual_row_heights(move |_: &H, _| height)
            .virtual_row_heights_version(height.to_bits())
            .virtual_overscan(built_ahead[0], built_ahead[1]);
        let list = col().key(self.made.clone()).w_full().child(list).on_mount(move |host: &mut H, tx: &mut Tx| {
            tx.scroll_key_to(opens_on.clone(), 0.0);
            if opening == top {
                tx.live_only();
            } else {
                opened(host, opening);
            }
        });
        // Rune rests on the nearest of the rows built, which a glide may go past.
        let glides = kept.glides();
        let snap = if glides { ScrollSnapType::None } else { ScrollSnapType::y_proximity() };
        let (viewport, turned) = (self.key, Rc::clone(&kept));
        col()
            .key(self.key)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .scroll_snap_type(snap)
            .on_wheel(move |_: &mut H, turn: WheelEvent, tx: &mut Tx| {
                if turn.precise || turn.dy == 0.0 {
                    return false;
                }
                let to = turned.turn(-turn.dy / height) - laid_out(turned.top.get()).start;
                let glide = ScrollGlide::new().spring(WheelCurve::FAST_START_SPRING).hand(true).pre_jump(false);
                tx.scroll_to_glide(viewport, 0.0, to as f32 * height, glide);
                true
            })
            .on_scroll_offset_state(move |host: &mut H, pos: ScrollPos, tx: &mut Tx| {
                let row = |offset: f32| first as f32 + offset / height;
                kept.moved(row(pos.offset[1]), pos.target.is_some());
                let goes_to = match (pos.source, pos.target) {
                    // The page's own glide goes where the page is already, whatever it passes.
                    (ScrollSource::Programmatic, Some([_, to])) => row(to),
                    _ => row(pos.offset[1]),
                }
                .round() as i32;
                // Laid out again, the rows only settle where they were.
                let mut shows_else = false;
                if pos.source != ScrollSource::None && goes_to != kept.top.get() {
                    kept.top.set(goes_to);
                    shows_else = scrolled(host, goes_to);
                }
                // The same rows, moved, are as they were built.
                if !shows_else && laid_out(kept.top.get()).start == first && kept.glides() == glides {
                    tx.live_only();
                }
            })
            .child(list)
    }
}

#[cfg(test)]
mod tests;
