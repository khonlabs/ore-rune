//! Which columns and rows of a grid each of its boxes is on: where it says, or on the next free
//! ones, row by row (CSS Grid §8.5).

use std::collections::HashSet;

use ore_core::document::{Frame, Tracks};

/// The most rows a grid has: past any page.
const MOST_ROWS: usize = 10_000;

/// A box and the columns and rows it is on.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place<'d> {
    pub item: &'d Frame,
    pub column: usize,
    pub columns: usize,
    pub row: usize,
    pub rows: usize,
}

/// Places `items` on a grid of so many `columns`, in their order.
pub(super) fn places(items: &[Frame], columns: usize) -> Vec<Place<'_>> {
    let mut items: Vec<&Frame> = items.iter().filter(|item| !item.look.is_placed()).collect();
    items.sort_by_key(|item| item.look.share.order);
    let mut taken = Taken::default();
    let mut places: Vec<Option<Place<'_>>> = vec![None; items.len()];
    let own = |item: &Frame| {
        let share = item.look.share;
        let [column, row] = [start(share.column, columns), start(share.row, 0)];
        // No further than the grid's last column.
        let last = columns.saturating_sub(column.unwrap_or(0)).max(1);
        let across = usize::from(share.column.span.max(1)).min(last);
        (column, across, row, usize::from(share.row.span.max(1)).min(MOST_ROWS))
    };
    // Those that say where they are on both, then those that say their row, then the rest.
    for (place, item) in places.iter_mut().zip(&items) {
        if let (Some(column), across, Some(row), down) = own(item) {
            *place = Some(taken.take(item, [column, row], [across, down]));
        }
    }
    for (place, item) in places.iter_mut().zip(&items) {
        if let (None, across, Some(row), down) = own(item) {
            let column = (0..).find(|column| taken.is_free([*column, row], [across, down])).unwrap_or(0);
            *place = Some(taken.take(item, [column, row], [across, down]));
        }
    }
    let mut next = [0, 0];
    for (place, item) in places.iter_mut().zip(&items) {
        let (column, across, None, down) = own(item) else { continue };
        if let Some(column) = column {
            next = [column, if column < next[0] { next[1] + 1 } else { next[1] }];
        }
        while next[1] < MOST_ROWS {
            let fits = column.is_some() || next[0] + across <= columns;
            if fits && taken.is_free(next, [across, down]) {
                break;
            }
            next = match column {
                Some(column) => [column, next[1] + 1],
                None if next[0] + 1 + across <= columns => [next[0] + 1, next[1]],
                None => [0, next[1] + 1],
            };
        }
        *place = Some(taken.take(item, next, [across, down]));
    }
    places.into_iter().flatten().collect()
}

/// The first column or row `tracks` names, on a grid with so many of them.
fn start(tracks: Tracks, count: usize) -> Option<usize> {
    match tracks.from? {
        0 => None,
        from if from > 0 => Some(usize::from(from.unsigned_abs()) - 1),
        from => Some((count + 1).saturating_sub(usize::from(from.unsigned_abs()))),
    }
}

/// The places of a grid boxes are on.
#[derive(Debug, Default)]
struct Taken {
    places: HashSet<[usize; 2]>,
}

impl Taken {
    fn is_free(&self, at: [usize; 2], size: [usize; 2]) -> bool {
        covered(at, size).all(|place| !self.places.contains(&place))
    }

    fn take<'d>(&mut self, item: &'d Frame, at: [usize; 2], size: [usize; 2]) -> Place<'d> {
        self.places.extend(covered(at, size));
        Place { item, column: at[0], columns: size[0], row: at[1], rows: size[1] }
    }
}

fn covered(at: [usize; 2], size: [usize; 2]) -> impl Iterator<Item = [usize; 2]> {
    (at[1]..at[1] + size[1]).flat_map(move |row| (at[0]..at[0] + size[0]).map(move |column| [column, row]))
}
