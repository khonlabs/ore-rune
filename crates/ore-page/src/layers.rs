//! What a page paints behind a box, over its fill: pictures and blends of colour, each as large and
//! where its page puts it, repeated over the box or once.

use std::f32::consts::{PI, SQRT_2};

use ore_core::document::{Blend, BlendShape, Border, Layer, LayerSize, Length, Paint, Sides};
use rune::{Color, El, PixelsWrap, el};

use crate::Source;
use crate::fragments::{Painter, paint};

/// The most copies of a blend are drawn over a box: a page that asks for more has a pattern finer
/// than reads as one.
const MOST_COPIES: usize = 256;

/// The most colours of one blend Rune draws at once.
const MOST_STOPS: usize = 16;

/// The most times a blend's colours go over: finer than that, they read as one.
const MOST_ROUNDS: f32 = 256.0;

/// Where a layer is painted, in its page's own pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tile {
    at: [f32; 2],
    size: [f32; 2],
}

impl<H: 'static, S: Source<H>> Painter<'_, '_, H, S> {
    /// `layer` over a box `size` large in the frame `border`, its corners as `round`. `None` while
    /// its picture isn't here.
    pub fn layer(&self, layer: &Layer, border: Sides<Border>, size: [f32; 2], round: [f32; 4]) -> Option<El> {
        let widths = border.map(|side| if side.shows() { side.width.get() } else { 0.0 });
        // It is placed in the box's frame, and painted under that too.
        let inner = [size[0] - widths.left - widths.right, size[1] - widths.top - widths.bottom];
        let own = match &layer.paint {
            Paint::Picture(source) => Some(self.page.loaded(*source)?.intrinsic_size()?),
            Paint::Blend(_) => None,
        };
        let tile = tile(layer, own, inner)?;
        let tile = Tile { at: [tile.at[0] + widths.left, tile.at[1] + widths.top], ..tile };
        let [width, height] = size.map(|length| length * self.times);
        let sheet = || el().absolute(0.0, 0.0).size(width, height);
        Some(match &layer.paint {
            Paint::Picture(source) => {
                let pixels = self.page.loaded(*source)?.pixels();
                let [x, y, across, down] = self.scaled(tile);
                match layer.repeats {
                    [true, true] => {
                        sheet().corners(round).pixels_wrap(pixels, [x, y, across, down], PixelsWrap::Repeat)
                    }
                    [true, false] => {
                        sheet().clip_corners(round).child(el().absolute(0.0, y).size(width, down).pixels_wrap(
                            pixels,
                            [x, 0.0, across, down],
                            PixelsWrap::Repeat,
                        ))
                    }
                    [false, true] => {
                        sheet().clip_corners(round).child(el().absolute(x, 0.0).size(across, height).pixels_wrap(
                            pixels,
                            [0.0, y, across, down],
                            PixelsWrap::Repeat,
                        ))
                    }
                    [false, false] => {
                        sheet().clip_corners(round).child(el().absolute(x, y).size(across, down).pixels(pixels))
                    }
                }
            }
            Paint::Blend(blend) if tile.at == [0.0; 2] && tile.size == size => {
                self.blended(|| sheet().corners(round), blend, size)
            }
            Paint::Blend(blend) => {
                let copies = copies(tile, layer.repeats, size).into_iter().map(|at| {
                    let [x, y, across, down] = self.scaled(Tile { at, ..tile });
                    self.blended(|| el().absolute(x, y).size(across, down), blend, tile.size)
                });
                sheet().clip_corners(round).children(copies.collect::<Vec<_>>())
            }
        })
    }

    /// The left, top, width and height of `tile` as drawn.
    fn scaled(&self, tile: Tile) -> [f32; 4] {
        [tile.at[0], tile.at[1], tile.size[0], tile.size[1]].map(|length| length * self.times)
    }

    /// What `element` makes, `size` large, painted with `blend`.
    fn blended(&self, element: impl Fn() -> El, blend: &Blend, size: [f32; 2]) -> El {
        let [width, height] = size;
        let point = |from: [Length; 2]| [from[0].of(width), from[1].of(height)];
        let share = |[x, y]: [f32; 2]| [x / width.max(1.0), y / height.max(1.0)];
        let (way, length) = match blend.shape {
            BlendShape::Along(_) | BlendShape::Corner { .. } => {
                let angle = angle(blend.shape, size);
                (Way::Along(angle), (width * angle.sin()).abs() + (height * angle.cos()).abs())
            }
            BlendShape::Out { from, circle } => {
                let from = point(from);
                let far = [from[0].max(width - from[0]), from[1].max(height - from[1])];
                // Out to the farthest corner.
                let radius = if circle { [far[0].hypot(far[1]); 2] } else { far.map(|side| side * SQRT_2) };
                (Way::Out { from: share(from), radius: radius.map(|radius| radius * self.times) }, radius[0])
            }
            BlendShape::Around { from, angle } => {
                (Way::Around { from: share(point(from)), angle: f32::from(angle) / 10.0 * PI / 180.0 }, 1.0)
            }
        };
        let mut bands = bands(stops(blend, length));
        if bands.len() == 1 {
            return way.paint(element(), bands.remove(0));
        }
        // More colours than Rune draws at once are drawn a stretch at a time, clear past its ends.
        el().absolute(0.0, 0.0)
            .size(width * self.times, height * self.times)
            .children(bands.into_iter().map(|stops| way.paint(element(), stops)).collect::<Vec<_>>())
    }
}

/// The way a blend runs over the box it is drawn on, places in it as shares of its sides.
#[derive(Clone, Copy, Debug)]
enum Way {
    /// In a line, clockwise from straight up.
    Along(f32),
    Out {
        from: [f32; 2],
        radius: [f32; 2],
    },
    Around {
        from: [f32; 2],
        angle: f32,
    },
}

impl Way {
    fn paint(self, element: El, stops: Vec<(f32, Color)>) -> El {
        match self {
            Self::Along(angle) => element.linear_gradient(angle, stops),
            Self::Out { from, radius } => element.radial_gradient(from, radius, stops),
            Self::Around { from, angle } => element.conic_gradient(from, angle, stops),
        }
    }
}

/// The way a blend in a line runs over a box `size` large, clockwise from straight up.
fn angle(shape: BlendShape, [width, height]: [f32; 2]) -> f32 {
    // Square to the box's other diagonal, so that both its corners are of one colour.
    let up = height.atan2(width);
    match shape {
        BlendShape::Along(tenths) => f32::from(tenths) / 10.0 * PI / 180.0,
        BlendShape::Corner { right: true, below: false } => up,
        BlendShape::Corner { right: true, below: true } => PI - up,
        BlendShape::Corner { right: false, below: true } => PI + up,
        BlendShape::Corner { right: false, below: false } => 2.0 * PI - up,
        BlendShape::Out { .. } | BlendShape::Around { .. } => 0.0,
    }
}

/// Where the first copy of `layer` stands in a box `room` large, and how large it is: a picture
/// `own` large, or a blend. `None` where nothing of it shows.
fn tile(layer: &Layer, own: Option<[f32; 2]>, room: [f32; 2]) -> Option<Tile> {
    let shares = own.map(|own| [room[0] / own[0], room[1] / own[1]]);
    let times = |by: f32| own.map_or(room, |own| own.map(|side| side * by));
    let size = match (layer.size, shares) {
        (LayerSize::Own, _) => own.unwrap_or(room),
        (LayerSize::Cover, Some([across, down])) => times(across.max(down)),
        (LayerSize::Contain, Some([across, down])) => times(across.min(down)),
        (LayerSize::Cover | LayerSize::Contain, None) => room,
        (LayerSize::Set(sides), _) => {
            let [width, height] = [sides[0].map(|side| side.of(room[0])), sides[1].map(|side| side.of(room[1]))];
            match (width, height, own) {
                (Some(width), Some(height), _) => [width, height],
                (Some(width), None, Some(own)) => [width, width * own[1] / own[0]],
                (None, Some(height), Some(own)) => [height * own[0] / own[1], height],
                (None, None, Some(own)) => own,
                (width, height, None) => [width.unwrap_or(room[0]), height.unwrap_or(room[1])],
            }
        }
    };
    let at = [0, 1].map(|axis| layer.at[axis].of(room[axis] - size[axis]));
    (size[0] > 0.0 && size[1] > 0.0 && size.iter().chain(&at).all(|length| length.is_finite()))
        .then_some(Tile { at, size })
}

/// Where the copies of `tile` stand that show in a box `room` large, repeated across and down it.
fn copies(tile: Tile, repeats: [bool; 2], room: [f32; 2]) -> Vec<[f32; 2]> {
    let along = |axis: usize| -> Vec<f32> {
        let (at, size) = (tile.at[axis], tile.size[axis]);
        if !repeats[axis] {
            return vec![at];
        }
        let first = at - (at / size).ceil() * size;
        (0..MOST_COPIES).map(|n| first + n as f32 * size).take_while(|at| *at < room[axis]).collect()
    };
    let down = along(1);
    let places = along(0).into_iter().flat_map(|x| down.iter().map(move |y| [x, *y]));
    places.take(MOST_COPIES).collect()
}

/// The colours of `blend` along a line `length` long, each with its place on it from 0 to 1.
fn stops(blend: &Blend, length: f32) -> Vec<(f32, Color)> {
    let place = |at: Length| if length > 0.0 { at.of(length) / length } else { 0.0 };
    let mut placed: Vec<(Option<f32>, Color)> =
        blend.stops.iter().map(|stop| (stop.at.map(place), paint(stop.color))).collect();
    let last = placed.len().saturating_sub(1);
    if let Some((at, _)) = placed.first_mut() {
        at.get_or_insert(0.0);
    }
    if let Some((at, _)) = placed.get_mut(last) {
        at.get_or_insert(1.0);
    }
    // None is before the one it follows, and those that don't say are spread between those that do.
    let mut whole: Vec<(f32, Color)> = Vec::with_capacity(placed.len());
    let mut n = 0;
    while n < placed.len() {
        let before = whole.last().map(|(at, _)| *at);
        let next = placed[n..].iter().position(|(at, _)| at.is_some()).map_or(placed.len() - 1, |next| n + next);
        let to = placed[next].0.unwrap_or(1.0).max(before.unwrap_or(f32::MIN));
        let from = before.unwrap_or(to);
        let count = (next - n + 1) as f32;
        whole.extend((n..=next).map(|index| (from + (to - from) * (index - n + 1) as f32 / count, placed[index].1)));
        n = next + 1;
    }
    within(if blend.repeats { repeated(whole) } else { whole })
}

/// `stops` between 0 and 1, the colours at either end those the line has there.
fn within(stops: Vec<(f32, Color)>) -> Vec<(f32, Color)> {
    let at = |place: f32| -> Option<Color> {
        let next = stops.iter().position(|(at, _)| *at > place);
        let after = match next {
            Some(0) => return stops.first().map(|(_, color)| *color),
            None => return stops.last().map(|(_, color)| *color),
            Some(next) => next,
        };
        let ((from, first), (to, second)) = (stops[after - 1], stops[after]);
        Some(first.mix_premul(second, (place - from) / (to - from)))
    };
    let mut kept: Vec<(f32, Color)> = Vec::with_capacity(stops.len() + 2);
    if stops.iter().any(|(place, _)| *place < 0.0) {
        kept.extend(at(0.0).map(|color| (0.0, color)));
    }
    kept.extend(stops.iter().copied().filter(|(place, _)| (0.0..=1.0).contains(place)));
    if stops.iter().any(|(place, _)| *place > 1.0) {
        kept.extend(at(1.0).map(|color| (1.0, color)));
    }
    kept
}

/// `stops` over and over, as far as either end of the line.
fn repeated(stops: Vec<(f32, Color)>) -> Vec<(f32, Color)> {
    let (Some((start, _)), Some((end, _))) = (stops.first().copied(), stops.last().copied()) else { return stops };
    let period = end - start;
    if period * MOST_ROUNDS < 1.0 {
        // Too fine to tell apart: what it looks like from afar.
        let count = stops.len() as f32;
        let sum = stops
            .iter()
            .fold([0.0; 4], |sum, (_, color)| [sum[0] + color.r, sum[1] + color.g, sum[2] + color.b, sum[3] + color.a]);
        let [r, g, b, a] = sum.map(|sum| sum / count);
        return vec![(0.0, Color { r, g, b, a })];
    }
    let (first, last) = ((-start / period).floor() as i32, ((1.0 - start) / period).ceil() as i32);
    let rounds = (first..last).map(|round| round as f32 * period);
    rounds.flat_map(|shift| stops.iter().map(move |(at, color)| (at + shift, *color))).collect()
}

/// `stops` in stretches of as many as Rune draws at once, each clear past its ends but for the
/// line's own.
fn bands(stops: Vec<(f32, Color)>) -> Vec<Vec<(f32, Color)>> {
    if stops.len() <= MOST_STOPS {
        return vec![stops];
    }
    let clear = |(at, color): (f32, Color)| (at, Color { a: 0.0, ..color });
    let last = stops.len() - 1;
    // Each starts at the colour the one before ends at, with room for a clear one at both ends.
    let step = MOST_STOPS - 3;
    let bands = (0..last).step_by(step).map(|from| {
        let to = (from + step).min(last);
        let before = (from > 0).then(|| clear(stops[from]));
        let after = (to < last).then(|| clear(stops[to]));
        before.into_iter().chain(stops[from..=to].iter().copied()).chain(after).collect()
    });
    bands.collect()
}

#[cfg(test)]
mod tests;
