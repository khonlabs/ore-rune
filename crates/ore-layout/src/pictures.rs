//! A picture's box: its own size, the page's, and the room it has.

use ore_core::document::{Extent, Image, Length, PictureFit};

use crate::boxes::{Edges, Size, outer};
use crate::engine::{Engine, Laid, Room};
use crate::wide::Wide;
use crate::{Fragment, Own, Pictured, Shown};

/// How large a picture is made.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PictureSize {
    /// Its box, from the outer edges of its frame.
    pub outer: [f32; 2],
    edges: Edges,
}

impl<'d> Engine<'d, '_> {
    /// How large `image` is in `room`, `free` of its width left to it.
    pub fn picture_size(&self, image: &Image, room: Room, free: f32) -> PictureSize {
        let look = &image.look;
        let edges = Edges::of(look, room.width);
        let around = [edges.across(), edges.down()];
        let content = |length: f32, axis: usize| outer(length, look.sizing, around[axis]) - around[axis];
        let across = |length: Length| content(length.of(room.width), 0);
        let down = |length: Length| {
            let height = length.fixed().or_else(|| room.height.map(|height| length.of(height)));
            height.map(|height| content(height, 1))
        };
        let own = self.own(image);
        let set = [look.width.and_then(Extent::length).map(across), look.height.and_then(down)];
        // How tall it is where only its width is known, and how wide where only its height is.
        let tall = |width: f32| match own {
            Some(Own::Picture([across, down])) => width * down / across,
            Some(Own::Words(_)) => self.measure.words(image, width),
            None => 0.0,
        };
        let wide = |height: f32| match own {
            Some(Own::Picture([across, down])) => height * across / down,
            Some(Own::Words(width)) => width,
            None => 0.0,
        };
        let least = [look.min_width.map_or(0.0, across), look.min_height.and_then(down).unwrap_or(0.0)];
        let most = [look.max_width.map_or(f32::MAX, across), look.max_height.and_then(down).unwrap_or(f32::MAX)];
        let most = [most[0].max(least[0]), most[1].max(least[1])];
        let bound = |length: f32, axis: usize| length.clamp(least[axis], most[axis]);
        let mut inner = match (set, own) {
            ([Some(width), Some(height)], _) => [bound(width, 0), bound(height, 1)],
            ([Some(width), None], _) => {
                let width = bound(width, 0);
                [width, bound(tall(width), 1)]
            }
            ([None, Some(height)], _) => {
                let height = bound(height, 1);
                [bound(wide(height), 0), height]
            }
            ([None, None], Some(Own::Picture(own))) => shaped(own, least, most),
            ([None, None], Some(Own::Words(width))) => {
                let width = bound(width.min(free - around[0]).max(0.0), 0);
                [width, bound(tall(width), 1)]
            }
            ([None, None], None) => [least[0], least[1]],
        };
        // A page wider than its room lets its pictures shrink into it, in their shape.
        let free = (free - around[0]).max(0.0);
        if self.gives && inner[0] > free {
            inner = match (own, set[1]) {
                (Some(Own::Words(_)), None) => [free, tall(free)],
                _ => [free, inner[1] * free / inner[0]],
            };
        }
        PictureSize { outer: [inner[0] + around[0], inner[1] + around[1]], edges }
    }

    /// How wide `image` asks to be, from the outer edges of its frame.
    pub fn picture_asks(&self, image: &Image) -> Wide {
        let look = &image.look;
        let free = Room { width: 0.0, height: None };
        let is_share = |length: Option<Length>| length.is_some_and(Length::is_share);
        let width = look.width.and_then(Extent::length);
        if is_share(width) || is_share(look.max_width) || is_share(look.min_width) {
            // A share of a room not known yet: as narrow as the room is, and no wider than the picture.
            let unbound = |length: Option<Length>| length.filter(|length| !length.is_share());
            let look = ore_core::document::Look {
                width: unbound(width).map(Extent::Length),
                max_width: unbound(look.max_width),
                min_width: unbound(look.min_width),
                ..look.clone()
            };
            let most = self.natural(&Image { look, ..image.clone() }, free);
            return Wide { least: Edges::of(&image.look, 0.0).across().min(most), most };
        }
        let most = self.natural(image, free);
        // One that may shrink is still something to see.
        let gives = self.gives || (width.is_none() && matches!(self.own(image), Some(Own::Words(_))));
        let least = if gives { most.min(LEAST_SEEN) } else { most };
        Wide { least, most }
    }

    /// How wide `image` is with all the room it asks for.
    fn natural(&self, image: &Image, room: Room) -> f32 {
        self.picture_size(image, room, f32::MAX).outer[0]
    }

    /// What `image` is by itself: nothing where that has no shape.
    fn own(&self, image: &Image) -> Option<Own> {
        self.measure.picture(image).filter(|own| match own {
            Own::Picture([width, height]) => *width > 0.0 && *height > 0.0,
            Own::Words(width) => *width > 0.0,
        })
    }

    pub fn image(&self, image: &'d Image, size: Size, room: Room) -> Laid<'d> {
        let made = self.picture_size(image, room, size.width);
        let outer = [size.width, size.height.unwrap_or(made.outer[1])];
        let edges = made.edges;
        let inner = [(outer[0] - edges.across()).max(0.0), (outer[1] - edges.down()).max(0.0)];
        let [width, height] = match self.own(image) {
            Some(Own::Picture(own)) => fitted(own, inner, image.fit),
            _ => inner,
        };
        // In the middle of its box where it isn't its shape.
        let left = edges.left() + (inner[0] - width) / 2.0;
        let top = edges.top() + (inner[1] - height) / 2.0;
        let content = [left, top, width, height];
        Laid::one(Fragment::new([0.0; 2], outer, Shown::Picture(Pictured { image, content })))
    }
}

/// How large a picture `own` large is drawn in a box `inner` large.
fn fitted(own: [f32; 2], inner: [f32; 2], fit: PictureFit) -> [f32; 2] {
    let [across, down] = [inner[0] / own[0], inner[1] / own[1]];
    let times = match fit {
        PictureFit::Fill => return inner,
        PictureFit::Contain => across.min(down),
        PictureFit::Cover => across.max(down),
        PictureFit::Own => 1.0,
    };
    own.map(|side| side * times)
}

/// How narrow a picture gives way to before the page is drawn smaller instead.
const LEAST_SEEN: f32 = 24.0;

/// A picture `own` large kept within `least` and `most` in its shape, as far as they let it (CSS 2.1
/// §10.4).
fn shaped(own: [f32; 2], least: [f32; 2], most: [f32; 2]) -> [f32; 2] {
    let [width, height] = own;
    let shape = width / height;
    let bound = |length: f32, axis: usize| length.clamp(least[axis], most[axis]);
    let over = [width > most[0], height > most[1]];
    let under = [width < least[0], height < least[1]];
    let by_width = |width: f32| [width, bound(width / shape, 1)];
    let by_height = |height: f32| [bound(height * shape, 0), height];
    match (over, under) {
        ([true, true], _) if most[0] / width <= most[1] / height => by_width(most[0]),
        ([true, true], _) => by_height(most[1]),
        (_, [true, true]) if least[0] / width <= least[1] / height => by_height(least[1]),
        (_, [true, true]) => by_width(least[0]),
        ([true, false], [false, true]) => [most[0], least[1]],
        ([false, true], [true, false]) => [least[0], most[1]],
        ([true, false], _) => by_width(most[0]),
        ([false, true], _) => by_height(most[1]),
        (_, [true, false]) => by_width(least[0]),
        (_, [false, true]) => by_height(least[1]),
        _ => own,
    }
}
