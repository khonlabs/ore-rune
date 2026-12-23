//! The frame lines round a box, and those the cells of a table share: solid, dashed or dotted,
//! doubled, carved or raised, each side in its own width and colour.

use ore_core::document::{Border, Line, LineInk, Sides};
use ore_ui::srgb;
use rune::{Color, El, LineCap, Path, Shape, StrokeStyle, el};

use crate::Source;
use crate::fragments::{Painter, paint};

/// The widest a line of dots is drawn in squares: larger dots are round.
const SQUARE_DOTS: f32 = 3.0;

/// The grey a browser draws a frame in that says no colour.
const GREY: u32 = 0x80_8080;

/// One side of a frame, as wide as it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drawn {
    width: f32,
    line: Line,
    color: Color,
}

/// Which side of a box a frame line is on, in the order the sides are in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edge {
    Top,
    Right,
    Bottom,
    Left,
}

impl Edge {
    const ALL: [Self; 4] = [Self::Top, Self::Right, Self::Bottom, Self::Left];

    /// Whether light from the top left falls on it where the box is raised.
    fn is_lit(self) -> bool {
        matches!(self, Self::Top | Self::Left)
    }
}

impl<H: 'static, S: Source<H>> Painter<'_, '_, H, S> {
    /// `element`, a box `size` large with corners as `round`, in the frame `border`: lines the page
    /// gives no colour are in `ink`.
    pub fn framed(&self, element: El, border: Sides<Border>, size: [f32; 2], round: [f32; 4], ink: Color) -> El {
        let sides = border.to_array().map(|side| self.side(side, ink));
        let shown: Vec<Drawn> = sides.iter().copied().flatten().collect();
        let Some(&first) = shown.first() else { return element };
        let widths = sides.map(|side| side.map_or(0.0, |side| side.width));
        let is_alike = shown.iter().all(|side| (side.line, side.color) == (first.line, first.color));
        let is_solid = |side: &Drawn| side.line == Line::Solid || (side.line == Line::Double && side.width < 3.0);
        if is_alike && is_solid(&first) {
            return element.border_sides(widths, first.color);
        }
        let [width, height] = size.map(|length| length * self.times);
        if round == [0.0; 4] {
            return element.child(el().absolute(0.0, 0.0).size(width, height).shape(drawn(
                sides,
                widths,
                [width, height],
            )));
        }
        if is_alike && shown.len() == 4 && matches!(first.line, Line::Dashed | Line::Dotted) {
            let [dash, gap] = dashes(first.line, first.width);
            return element.border(first.width, first.color).border_dash(dash, gap);
        }
        // Round a corner, one side's line goes over into the next's, each colour a ring of its own.
        let ring = |n: usize, side: Drawn, from: f32, to: f32, is_outer: bool| {
            let inset = widths.map(|width| width * from);
            let [top, right, bottom, left] = inset;
            let own = std::array::from_fn(|other| if other == n { side.width * (to - from) } else { 0.0 });
            let within = |corner: f32, beside: [f32; 2]| (corner - beside[0].max(beside[1])).max(0.0);
            el().absolute(left, top)
                .size(width - left - right, height - top - bottom)
                .corners([
                    within(round[0], [top, left]),
                    within(round[1], [top, right]),
                    within(round[2], [bottom, right]),
                    within(round[3], [bottom, left]),
                ])
                .border_sides(own, shade(side.color, side.line, Edge::ALL[n], is_outer))
        };
        let rings = sides.into_iter().enumerate().filter_map(|(n, side)| Some((n, side?)));
        let rings = rings.flat_map(|(n, side)| match side.line {
            Line::Double if side.width >= 3.0 => {
                let third = third(side.width);
                vec![ring(n, side, 0.0, third, true), ring(n, side, 1.0 - third, 1.0, false)]
            }
            Line::Groove | Line::Ridge => vec![ring(n, side, 0.0, 0.5, true), ring(n, side, 0.5, 1.0, false)],
            _ => vec![ring(n, side, 0.0, 1.0, true)],
        });
        element.children(rings.collect::<Vec<_>>())
    }

    /// A line across the page (`<hr>`), `size` large: on a page its sender designed, carved in it as a
    /// browser draws one.
    pub fn rule(&self, [width, height]: [f32; 2]) -> El {
        let c = &self.page.k.c;
        if !self.page.is_designed() || self.page.k.dark {
            return el().fill(c.border_base);
        }
        let half = |down: f32, color: Color| {
            let size = [width, height / 2.0].map(|length| length * self.times);
            el().absolute(0.0, down * size[1]).size(size[0], size[1]).fill(color)
        };
        el().child(half(0.0, srgb(0x9a_9a9a))).child(half(1.0, srgb(0xee_eeee)))
    }

    /// A frame line cells of a table share, along the longer side of `size`.
    pub fn edge(&self, border: Border, size: [f32; 2], ink: Color) -> El {
        let Some(side) = self.side(border, ink) else { return el() };
        if side.line == Line::Solid {
            return el().fill(side.color);
        }
        let [width, height] = size.map(|length| length * self.times);
        let edge = if width >= height { Edge::Top } else { Edge::Left };
        let sides = Edge::ALL.map(|of| (of == edge).then_some(Drawn { width: width.min(height), ..side }));
        el().shape(drawn(sides, sides.map(|side| side.map_or(0.0, |side| side.width)), [width, height]))
    }

    fn side(&self, border: Border, ink: Color) -> Option<Drawn> {
        let (line, color) = match border.ink {
            LineInk::Text => (border.line, ink),
            LineInk::Of(color) => (border.line, paint(color)),
            LineInk::Reader if self.page.is_designed() => (border.line, srgb(GREY)),
            // Among words with no design, a line is one of Ore's.
            LineInk::Reader => (Line::Solid, self.page.k.c.border_base),
        };
        border.shows().then(|| Drawn { width: border.width.get() * self.times, line, color })
    }
}

/// The frame lines `sides` of a square-cornered box `size` large, which are `widths` wide: each meets
/// its neighbours along the diagonal of their corner.
fn drawn(sides: [Option<Drawn>; 4], widths: [f32; 4], size: [f32; 2]) -> Shape {
    let mut shape = Shape::new();
    for (edge, side) in Edge::ALL.into_iter().zip(sides) {
        let Some(side) = side else { continue };
        let band = |shape: Shape, from: f32, to: f32, color: Color| {
            shape.fill_crisp(band(edge, widths, size, from, to), color)
        };
        shape = match side.line {
            Line::Dashed | Line::Dotted => dashed(shape, edge, side, size),
            Line::Double if side.width >= 3.0 => {
                let third = third(side.width);
                band(band(shape, 0.0, third, side.color), 1.0 - third, 1.0, side.color)
            }
            Line::Groove | Line::Ridge => {
                let shape = band(shape, 0.0, 0.5, shade(side.color, side.line, edge, true));
                band(shape, 0.5, 1.0, shade(side.color, side.line, edge, false))
            }
            line => band(shape, 0.0, 1.0, shade(side.color, line, edge, true)),
        };
    }
    shape
}

/// How much of a double line `width` wide each of its two takes: a third of it, in whole pixels.
fn third(width: f32) -> f32 {
    (width / 3.0).round().max(1.0) / width
}

/// The part of the frame line at `edge` that is `from` to `to` of the way in across it.
fn band(edge: Edge, widths: [f32; 4], size: [f32; 2], from: f32, to: f32) -> Vec<[f32; 2]> {
    let inset = |by: f32| {
        let [top, right, bottom, left] = widths.map(|width| width * by);
        [left, top, size[0] - right, size[1] - bottom]
    };
    let ([l, t, r, b], [il, it, ir, ib]) = (inset(from), inset(to));
    match edge {
        Edge::Top => vec![[l, t], [r, t], [ir, it], [il, it]],
        Edge::Right => vec![[r, t], [r, b], [ir, ib], [ir, it]],
        Edge::Bottom => vec![[r, b], [l, b], [il, ib], [ir, ib]],
        Edge::Left => vec![[l, b], [l, t], [il, it], [il, ib]],
    }
}

/// `shape` with the dashes or dots of `side` along `edge`, spaced to end where the line does.
fn dashed(shape: Shape, edge: Edge, side: Drawn, [width, height]: [f32; 2]) -> Shape {
    let half = side.width / 2.0;
    let ([x, y], [dx, dy], length) = match edge {
        Edge::Top => ([0.0, half], [1.0, 0.0], width),
        Edge::Right => ([width - half, 0.0], [0.0, 1.0], height),
        Edge::Bottom => ([0.0, height - half], [1.0, 0.0], width),
        Edge::Left => ([half, 0.0], [0.0, 1.0], height),
    };
    let is_round = side.line == Line::Dotted && side.width > SQUARE_DOTS;
    let [dash, gap] = dashes(side.line, side.width);
    // A round dot is a stroke of no length, its two ends half a disc each.
    let (dash, gap, inset) = if is_round { (0.01, dash + gap, half) } else { (dash, gap, 0.0) };
    let run = (length - 2.0 * inset).max(0.0);
    let gap = evened(run, dash, gap);
    let at = |along: f32| [x + dx * along, y + dy * along];
    let cap = if is_round { LineCap::Round } else { LineCap::Butt };
    let style = StrokeStyle::new().with_cap(cap).with_dash_array([dash, gap]);
    let path = Path::new().move_to(at(inset)).line_to(at(inset + run));
    shape.stroke_path_styled(&path, side.width, &style, side.color)
}

/// How long the dashes of a line `width` wide are, and how far apart, as Chromium draws them.
fn dashes(line: Line, width: f32) -> [f32; 2] {
    match line {
        Line::Dotted => [width, width],
        _ if width >= 3.0 => [2.0 * width, width],
        _ => [3.0 * width, 2.0 * width],
    }
}

/// The room between dashes nearest to `gap` with which a line `run` long ends in a whole one.
fn evened(run: f32, dash: f32, gap: f32) -> f32 {
    let fewest = ((run + gap) / (dash + gap)).floor();
    let of = |count: f32| if count > 1.0 { (run - count * dash) / (count - 1.0) } else { gap };
    let [wider, tighter] = [of(fewest), of(fewest + 1.0)];
    if tighter <= 0.0 || (wider - gap).abs() < (tighter - gap).abs() { wider } else { tighter }
}

/// The colour a frame line of `color` is drawn in at `edge`, in its outer half or its inner one: a
/// carved or raised one is lighter where light from the top left falls, and darker where none does.
fn shade(color: Color, line: Line, edge: Edge, is_outer: bool) -> Color {
    let is_dark = match line {
        Line::Inset => edge.is_lit(),
        Line::Outset => !edge.is_lit(),
        Line::Groove => edge.is_lit() == is_outer,
        Line::Ridge => edge.is_lit() != is_outer,
        _ => return color,
    };
    /// How much lighter or darker, of white, as Chromium has it.
    const STEP: f32 = 0.33;
    /// What it draws black as, which has no darker.
    const BLACK: [f32; 2] = [84.0 / 255.0, 168.0 / 255.0];
    let channels = [color.r, color.g, color.b].map(rune::color::srgb_encode);
    let brightest = channels.into_iter().fold(0.0, f32::max);
    let to = if is_dark { (brightest - STEP).max(0.0) } else { (brightest + STEP).min(1.0) };
    let [r, g, b] = if brightest == 0.0 {
        [BLACK[usize::from(!is_dark)]; 3]
    } else {
        channels.map(|channel| channel * to / brightest)
    }
    .map(rune::color::srgb_decode);
    Color { r, g, b, a: color.a }
}

#[cfg(test)]
mod tests;
