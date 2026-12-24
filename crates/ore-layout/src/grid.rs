//! Boxes on a grid of columns and rows (CSS Grid Layout): which of its places each is on
//! ([`places`]), how large its columns and rows are ([`tracks`]), and each box in its place.

mod places;
mod tracks;

use ore_core::document::{Columns, Cross, Grid, Length, Track, TrackSize};

use crate::along::{before, span, starts};
use crate::boxes::{Case, Size, Want};
use crate::engine::{Engine, Laid, NEAR, Room, Setting};
use crate::placed::Placed;
use crate::thing::Thing;
use crate::wide::Wide;

use places::{Place, places};
use tracks::{Ask, sizes};

/// The most columns a grid has: past any page.
const MOST: usize = 1000;

impl<'d> Engine<'d, '_> {
    /// How wide what is in `grid` asks to be.
    pub fn grid_asks(&self, grid: &'d Grid) -> Wide {
        let columns = columns(&grid.columns, None, grid.gap.across.get());
        let (places, columns) = placed(grid, columns);
        let gap = grid.gap.across.get();
        let whole = |pick: fn(Wide) -> f32| {
            let asks: Vec<Ask> = places
                .iter()
                .map(|place| {
                    let wide = pick(self.asks_around(Thing::Frame(place.item)));
                    Ask { over: place.columns.clone(), wide: Wide { least: wide, most: wide } }
                })
                .collect();
            reach(&sizes(&columns, &asks, None, gap), gap)
        };
        let least = whole(|wide| wide.least);
        Wide { least, most: whole(|wide| wide.most).max(least) }
    }

    pub fn grid(&self, grid: &'d Grid, size: Size, room: Room, setting: Setting) -> Laid<'d> {
        let look = &grid.look;
        let case = Case::of(look, size, room);
        let inner = case.room();
        let gap = [grid.gap.across.get(), grid.gap.down.get()];
        let (places, columns) = placed(grid, columns(&grid.columns, Some(inner.width), gap[0]));
        let asks: Vec<Ask> = places
            .iter()
            .map(|place| Ask { over: place.columns.clone(), wide: self.asks_around(Thing::Frame(place.item)) })
            .collect();
        let widths = sizes(&columns, &asks, Some(inner.width), gap[0]);
        let lefts = starts(0.0, &widths, gap[0]);

        // Each box as wide as its columns let it, for how tall its rows are.
        let mut laid: Vec<Laid<'d>> = places
            .iter()
            .map(|place| {
                let width = span(&widths, place.columns.clone(), gap[0]);
                self.on_grid(place, grid.across, Room { width, height: None }, None, setting)
            })
            .collect();
        let count = places.iter().map(|place| place.rows.end).max().unwrap_or(0).max(grid.rows.len());
        let rows: Vec<Track> = (0..count).map(|row| grid.rows.get(row).copied().unwrap_or_default()).collect();
        let asks: Vec<Ask> = places
            .iter()
            .zip(&laid)
            .map(|(place, laid)| {
                let margin = place.item.look.margin.map(|margin| margin.of(0.0));
                let height = laid.size[1] + margin.top + margin.bottom;
                Ask { over: place.rows.clone(), wide: Wide { least: height, most: height } }
            })
            .collect();
        let whole = inner.height.or((case.least_inside() > 0.0).then_some(case.least_inside()));
        let whole =
            whole.filter(|whole| inner.height.is_some() || reach(&sizes(&rows, &asks, None, gap[1]), gap[1]) < *whole);
        let heights = sizes(&rows, &asks, whole, gap[1]);
        let tops = starts(0.0, &heights, gap[1]);

        let mut content = Laid::default();
        for (place, laid) in places.iter().zip(&mut laid) {
            let look = &place.item.look;
            let area = [span(&widths, place.columns.clone(), gap[0]), span(&heights, place.rows.clone(), gap[1])];
            let margin = look.margin.map(|margin| margin.of(area[0]));
            let auto = look.margin.map(|margin| margin.is_auto());
            let cross = look.share.cross.unwrap_or(grid.down);
            let height = area[1] - margin.top - margin.bottom;
            let fills = cross == Cross::Stretch && !auto.top && !auto.bottom && look.height.is_none();
            if fills && height > laid.size[1] + NEAR && self.may_go_again() {
                let room = Room { width: area[0], height: Some(area[1]) };
                *laid = self.on_grid(place, grid.across, room, Some(height), setting);
            }
            let left = area[0] - laid.size[0] - margin.left - margin.right;
            let over = height - laid.size[1];
            let across = before(left, [auto.left, auto.right], grid.across) + margin.left;
            let down = before(over, [auto.top, auto.bottom], cross) + margin.top;
            let from = lefts[place.columns.start] + across;
            let from = if setting.is_right_to_left() { inner.width - from - laid.size[0] } else { from };
            let top = tops[place.rows.start] + down;
            content.add(std::mem::take(laid), [from, top]);
        }
        for item in grid.items.iter().filter(|item| item.look.is_placed()) {
            content.placed.push(Placed { thing: Thing::Frame(item), at: [0.0; 2], setting });
        }
        content.size = [inner.width, reach(&heights, gap[1])];
        let height = case.tall(content.size[1]);
        let mut laid = self.enclose(look, None, &case, height, content);
        laid.last = laid.first;
        laid
    }

    /// The box on `place`, in the `room` its columns and rows leave it.
    fn on_grid(&self, place: &Place<'d>, across: Cross, room: Room, height: Option<f32>, setting: Setting) -> Laid<'d> {
        let thing = Thing::Frame(place.item);
        let margin = place.item.look.margin;
        let free = room.width - margin.left.of(room.width) - margin.right.of(room.width);
        let fills = across == Cross::Stretch && !crate::boxes::takes_rest(&margin);
        let width = self.width(thing, room, free, if fills { Want::Fill } else { Want::Fit });
        self.lay(thing, Size { width, height }, room, setting, None)
    }
}

/// The columns `columns` come to in a grid `width` wide.
fn columns(columns: &Columns, width: Option<f32>, gap: f32) -> (Vec<Track>, bool) {
    match columns {
        Columns::Named(tracks) => (tracks.clone(), false),
        Columns::Repeated { track, fit } => {
            let length = |size: TrackSize| match size {
                TrackSize::Length(length) => width.map(|width| length.of(width)).or(length.fixed()),
                _ => None,
            };
            let own = length(track.least).or(length(track.most)).unwrap_or(0.0);
            let count = match width {
                Some(width) if own + gap > 0.0 => ((width + gap + NEAR) / (own + gap)).floor().max(1.0) as usize,
                _ => 1,
            };
            (vec![*track; count.min(MOST)], *fit)
        }
    }
}

/// Where each of the boxes of `grid` is on it, and its columns, those its boxes add included.
fn placed(grid: &Grid, (mut columns, fits): (Vec<Track>, bool)) -> (Vec<Place<'_>>, Vec<Track>) {
    let places = places(&grid.items, columns.len().max(1));
    let used = places.iter().map(|place| place.columns.end).max().unwrap_or(0);
    if fits {
        // Those with nothing on them take no room.
        columns.truncate(used.max(1));
    }
    let count = columns.len().max(used);
    columns.resize(count, Track::default());
    (places, columns)
}

/// How far all of `sizes` reach, with `gap` between them.
fn reach(sizes: &[f32], gap: f32) -> f32 {
    span(sizes, 0..sizes.len(), gap)
}

/// Whether `length` waits for how large its grid is.
fn waits(length: Length, whole: Option<f32>) -> bool {
    length.is_share() && whole.is_none()
}
