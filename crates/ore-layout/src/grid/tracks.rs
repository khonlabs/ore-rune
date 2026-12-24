//! How large a grid's columns or rows are: each as its page asks, from what is on it and the room
//! the grid has (CSS Grid §12).

use std::ops::Range;

use ore_core::document::{Track, TrackSize};

use super::waits;
use crate::engine::NEAR;
use crate::wide::Wide;

/// What a box asks of the columns, or the rows, it is on.
#[derive(Clone, Debug)]
pub(super) struct Ask {
    pub over: Range<usize>,
    pub wide: Wide,
}

/// A track being sized: how large it is so far, and at most.
#[derive(Clone, Copy, Debug)]
struct Sized {
    track: Track,
    size: f32,
    limit: f32,
}

impl Sized {
    /// Its part of the room left over, where it takes one.
    fn share(&self) -> f32 {
        match self.track.most {
            TrackSize::Share(share) => f32::from(share) / 100.0,
            _ => 0.0,
        }
    }
}

/// How large each of `tracks` is for what `asks` of them, in a grid `whole` large, where that is
/// known, with `gap` between them.
pub(super) fn sizes(tracks: &[Track], asks: &[Ask], whole: Option<f32>, gap: f32) -> Vec<f32> {
    let length = |size: TrackSize| match size {
        TrackSize::Length(length) if !waits(length, whole) => Some(length.of(whole.unwrap_or(0.0)).max(0.0)),
        _ => None,
    };
    let mut sized: Vec<Sized> = tracks
        .iter()
        .map(|track| {
            let size = length(track.least).unwrap_or(0.0);
            Sized { track: *track, size, limit: length(track.most).map_or(f32::MAX, |most| most.max(size)) }
        })
        .collect();

    hold(&mut sized, asks, whole, gap);
    let gaps = gap * tracks.len().saturating_sub(1) as f32;
    let taken = |sized: &[Sized]| sized.iter().map(|track| track.size).sum::<f32>() + gaps;
    let shares: f32 = sized.iter().map(Sized::share).sum();
    let Some(whole) = whole else {
        // As large as what is in them asks for.
        for track in sized.iter_mut().filter(|track| track.share() == 0.0 && track.limit < f32::MAX) {
            track.size = track.size.max(track.limit);
        }
        let part = sized
            .iter()
            .enumerate()
            .filter(|(_, track)| track.share() > 0.0)
            .map(|(index, track)| track.size.max(asks_most(asks, index)) / track.share().max(1.0));
        let part = part.fold(0.0, f32::max);
        sized.iter_mut().filter(|track| track.share() > 0.0).for_each(|track| {
            track.size = track.size.max(part * track.share());
        });
        return sized.into_iter().map(|track| track.size).collect();
    };

    // Each up to what it asks for at most, all alike, as far as the room goes.
    loop {
        let left = whole - taken(&sized);
        let open = |track: &Sized| track.share() == 0.0 && track.size < track.limit - NEAR;
        let count = sized.iter().filter(|track| open(track)).count();
        if left <= NEAR || count == 0 {
            break;
        }
        let more = left / count as f32;
        sized.iter_mut().filter(|track| open(track)).for_each(|track| {
            track.size = track.limit.min(track.size + more);
        });
    }
    if shares > 0.0 {
        let part = part(&sized, whole - gaps);
        sized.iter_mut().filter(|track| track.share() > 0.0).for_each(|track| {
            track.size = track.size.max(part * track.share());
        });
        return sized.into_iter().map(|track| track.size).collect();
    }
    // What is still left goes to those as large as what is in them.
    let left = whole - taken(&sized);
    let grows = |track: &Sized| track.track.most == TrackSize::Content;
    let count = sized.iter().filter(|track| grows(track)).count();
    if left > 0.0 && count > 0 {
        sized.iter_mut().filter(|track| grows(track)).for_each(|track| track.size += left / count as f32);
    }
    sized.into_iter().map(|track| track.size).collect()
}

/// The most what is on the track `index` alone asks for.
fn asks_most(asks: &[Ask], index: usize) -> f32 {
    let on = asks.iter().filter(|ask| ask.over == (index..index + 1));
    on.map(|ask| ask.wide.most).fold(0.0, f32::max)
}

/// Makes `sized` hold what `asks` of them: those over one track first, then those over more.
fn hold(sized: &mut [Sized], asks: &[Ask], whole: Option<f32>, gap: f32) {
    let is_own = |size: TrackSize| match size {
        TrackSize::Length(length) => waits(length, whole),
        _ => true,
    };
    let mut asks: Vec<&Ask> = asks.iter().collect();
    asks.sort_by_key(|ask| ask.over.len());
    let mut limits: Vec<f32> = vec![0.0; sized.len()];
    for ask in asks {
        let Some(on) = sized.get_mut(ask.over.clone()) else { continue };
        let gaps = gap * (ask.over.len() - 1) as f32;
        let shares = on.iter().any(|track| track.share() > 0.0);
        // Over several, one that takes a part of the room left holds what the others don't.
        let holds =
            |track: &Sized| is_own(track.track.least) && (ask.over.len() == 1 || !shares || track.share() > 0.0);
        let count = on.iter().filter(|track| holds(track)).count();
        let wants = |track: &Sized| if track.track.least == TrackSize::Most { ask.wide.most } else { ask.wide.least };
        let want = on.iter().filter(|track| holds(track)).map(wants).fold(0.0, f32::max);
        let lacks = want - gaps - on.iter().map(|track| track.size).sum::<f32>();
        if lacks > 0.0 && count > 0 {
            on.iter_mut().filter(|track| holds(track)).for_each(|track| track.size += lacks / count as f32);
        }
        let grows = |track: &Sized| is_own(track.track.most) && track.share() == 0.0;
        let own = &mut limits[ask.over.clone()];
        let reached: f32 = on.iter().zip(own.iter()).map(|(track, limit)| track.size.max(*limit)).sum();
        let most =
            if on.iter().any(|track| track.track.most == TrackSize::Least) { ask.wide.least } else { ask.wide.most };
        let lacks = most - gaps - reached;
        let count = on.iter().filter(|track| grows(track)).count();
        for (track, limit) in on.iter().zip(own.iter_mut()).filter(|(track, _)| grows(track)) {
            *limit = limit.max(track.size) + if lacks > 0.0 { lacks / count as f32 } else { 0.0 };
        }
    }
    for (track, limit) in sized.iter_mut().zip(limits) {
        if is_own(track.track.most) && track.share() == 0.0 {
            track.limit = limit.max(track.size);
        }
        track.limit = track.limit.max(track.size);
    }
}

/// How large one part of the room left over is, `whole` of it for all of `sized`: what is larger than
/// its parts already takes none.
fn part(sized: &[Sized], whole: f32) -> f32 {
    let mut takes: Vec<bool> = sized.iter().map(|track| track.share() > 0.0).collect();
    loop {
        let held: f32 = sized.iter().zip(&takes).filter(|(_, takes)| !**takes).map(|(track, _)| track.size).sum();
        let shares: f32 = sized.iter().zip(&takes).filter(|(_, takes)| **takes).map(|(track, _)| track.share()).sum();
        let part = (whole - held).max(0.0) / shares.max(1.0);
        let mut is_done = true;
        for (track, takes) in sized.iter().zip(&mut takes) {
            if *takes && track.size > part * track.share() + NEAR {
                (*takes, is_done) = (false, false);
            }
        }
        if is_done {
            return part;
        }
    }
}
