//! How an element's box looks and takes room, from what its styles declare.

use ore_core::document::{
    Anchor, Border, Clear, Color, Extent, Length, LineInk, Look, Margin, Opacity, Position, Px, Shadow, Share, Sides,
    Sizing, Space, VerticalAlign, Window,
};

use super::super::css::{BorderSide, Declared, Dimension, Ink, Placement, Scale, VerticalValue};

/// How wide what holds a box is taken to be for its margins above and below, which CSS measures by
/// it: as wide as mail is designed.
const NOMINAL_WIDTH: f32 = 600.0;

/// What a box's lengths and colours are measured by: its text's size and colour, and the window.
#[derive(Clone, Copy, Debug)]
pub(super) struct By {
    pub scale: Scale,
    pub ink: Option<Color>,
    pub window: Window,
}

impl By {
    fn color(self, ink: Option<Ink>) -> Option<Color> {
        ink.and_then(|ink| ink.used(self.window.scheme, self.ink))
    }

    fn length(self, length: Option<Dimension>) -> Length {
        length.and_then(|length| length.length(self.scale)).unwrap_or_default()
    }
}

/// The look `declared` gives a box, but for the pictures painted on it, whose places in the document
/// it doesn't know, and for the margins above and below it ([`room`]).
pub(super) fn look(declared: &Declared, by: By) -> Look {
    let [top, right, bottom, left] = declared.border.map(|side| border(side, by));
    let padding = declared.padding.map(|side| by.length(side));
    let across = |size: Option<Dimension>| size.map(Dimension::across);
    let (width, width_least, width_most) = extent(across(declared.width), by);
    let (height, height_least, height_most) = extent(declared.height, by);
    let bound = |declared: Option<Dimension>, own: Option<Length>, pick: fn(f32, f32) -> f32| {
        let (length, _, _) = extent(across(declared), by);
        tighter(length.and_then(Extent::length), own, pick)
    };
    Look {
        fill: by.color(declared.background).filter(|fill| !fill.is_clear()),
        border: Sides { top, right, bottom, left },
        radius: declared.radius.map(|corner| by.length(corner)),
        shadows: declared
            .shadows
            .iter()
            .map(|shadow| {
                let [right, down, blur, spread] = shadow.lengths.map(|length| px(length, by.scale));
                Shadow { right, down, blur, spread, color: by.color(shadow.ink), inset: shadow.inset }
            })
            .filter(|shadow| !shadow.color.is_some_and(Color::is_clear))
            .collect(),
        opacity: declared.opacity.map_or(Opacity::FULL, Opacity::new),
        overflow: declared.overflow.unwrap_or_default(),
        padding: Sides::of(padding),
        margin: Sides {
            right: margin(declared.margin[1], by),
            left: margin(declared.margin[3], by),
            ..Sides::default()
        },
        width,
        min_width: bound(declared.min_width, width_least, f32::max).filter(|width| !width.is_zero()),
        max_width: bound(declared.max_width, width_most, f32::min),
        height: height.and_then(Extent::length),
        min_height: bound(declared.min_height, height_least, f32::max).filter(|height| !height.is_zero()),
        max_height: bound(declared.max_height, height_most, f32::min),
        sizing: if declared.border_box == Some(true) && has_size(declared) { Sizing::Border } else { Sizing::Content },
        float: declared.float.flatten().filter(|_| declared.position != Some(Placement::Around)),
        clear: declared.clear.unwrap_or_default(),
        position: position(declared, by),
        ..Look::default()
    }
}

/// Whether it sets a size its padding and frame lines may be part of.
fn has_size(declared: &Declared) -> bool {
    let sizes = [declared.width, declared.min_width, declared.max_width];
    let heights = [declared.height, declared.min_height, declared.max_height];
    sizes.into_iter().chain(heights).flatten().any(|size| size != Dimension::Auto)
}

/// The room `declared` asks for above and below a box, or, where it says nothing of it, the
/// browser's own `times` its text's size.
pub(super) fn room(declared: &Declared, times: f32, by: By) -> (Space, Space) {
    let room = |side: Option<Dimension>| match side {
        Some(margin) => Space::px(Px::new(margin.length(by.scale).map_or(0.0, |margin| margin.of(NOMINAL_WIDTH)))),
        None => Space::own(Px::new(times * by.scale.font)),
    };
    (room(declared.margin[0]), room(declared.margin[2]))
}

/// `look`'s margins above and below as well as beside it, for a box whose margins meet no others:
/// one of a row's, one in a line, one set to a side.
pub(super) fn with_margins(mut look: Look, declared: &Declared, times: f32, by: By) -> Look {
    let own = Margin::px(times * by.scale.font);
    look.margin.top = declared.margin[0].map_or(own, |side| margin(Some(side), by));
    look.margin.bottom = declared.margin[2].map_or(own, |side| margin(Some(side), by));
    look
}

/// What `declared` asks for as one of a flexible row's boxes or a grid's.
pub(super) fn share(declared: &Declared, by: By) -> Share {
    let part = |part: Option<f32>, own: u16| part.map_or(own, |part| (part.min(600.0) * 100.0).round() as u16);
    Share {
        grow: part(declared.grow, 0),
        shrink: part(declared.shrink, 100),
        basis: declared.basis.and_then(|basis| basis.length(by.scale)),
        cross: declared.cross_self,
        order: declared.order.unwrap_or(0),
        ..Share::default()
    }
}

/// Where `vertical` puts a box or a picture down its line: on the baseline where `None`.
pub(super) fn vertical(vertical: Option<VerticalValue>, by: By) -> Option<VerticalAlign> {
    match vertical? {
        VerticalValue::At(VerticalAlign::Baseline) => None,
        VerticalValue::At(at) => Some(at),
        VerticalValue::Raised(up) => up.length(by.scale).filter(|up| !up.is_zero()).map(VerticalAlign::Raised),
    }
}

/// Whether what `look` is of takes no room down the page while nothing is in it, and changes
/// nothing around it.
pub(super) fn is_flat(look: &Look) -> bool {
    look.padding.top.is_zero()
        && look.padding.bottom.is_zero()
        && look.border.top.width.is_zero()
        && look.border.bottom.width.is_zero()
        && look.height.is_none_or(Length::is_zero)
        && look.min_height.is_none_or(Length::is_zero)
        && look.clear == Clear::Nothing
}

pub(super) fn px(length: Dimension, scale: Scale) -> Px {
    Px::new(length.length(scale).map_or(0.0, |length| length.of(0.0)))
}

fn border(side: BorderSide, by: By) -> Border {
    let Some((width, line)) = side.drawn() else { return Border::default() };
    let width = px(width, by.scale);
    // Whole pixels, as browsers draw one, and never none of it.
    let width = if width.is_zero() { width } else { Px::new(width.get().floor().max(1.0)) };
    let ink = match side.ink {
        Some(Ink::Line) => LineInk::Reader,
        Some(ink) => ink.used(by.window.scheme, by.ink).map_or(LineInk::Text, LineInk::Of),
        None => by.ink.map_or(LineInk::Text, LineInk::Of),
    };
    if width.is_zero() { Border::default() } else { Border { width, line, ink } }
}

fn margin(side: Option<Dimension>, by: By) -> Margin {
    match side {
        Some(Dimension::Auto) => Margin::Auto,
        side => Margin::Length(by.length(side)),
    }
}

/// How large a side is asked to be, and the bounds its sum is kept between.
fn extent(size: Option<Dimension>, by: By) -> (Option<Extent>, Option<Length>, Option<Length>) {
    match size {
        None | Some(Dimension::Auto) => (None, None, None),
        Some(Dimension::Fit) => (Some(Extent::Fit), None, None),
        Some(Dimension::Least) => (Some(Extent::Least), None, None),
        Some(Dimension::Most) => (Some(Extent::Most), None, None),
        Some(size) => match size.bounded(by.scale) {
            Some((length, least, most)) => (Some(Extent::Length(length)), least, most),
            None => (None, None, None),
        },
    }
}

/// The one of two bounds that `pick` leaves, as wide as mail is designed.
fn tighter(a: Option<Length>, b: Option<Length>, pick: fn(f32, f32) -> f32) -> Option<Length> {
    match (a, b) {
        (Some(a), Some(b)) => {
            let (x, y) = (a.of(NOMINAL_WIDTH), b.of(NOMINAL_WIDTH));
            Some(if pick(x, y) == x { a } else { b })
        }
        (a, b) => a.or(b),
    }
}

fn position(declared: &Declared, by: By) -> Option<Position> {
    let from = match declared.position? {
        Placement::Flow => return None,
        Placement::Itself => Anchor::Itself,
        Placement::Around => Anchor::Around,
    };
    let inset = declared.inset.map(|side| side.and_then(|side| side.length(by.scale)));
    Some(Position { from, inset: Sides::of(inset), layer: declared.layer })
}
