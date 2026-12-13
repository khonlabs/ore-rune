//! The boxes a page drew: their room, frame lines, corners, fill and the picture behind them, how
//! wide they are, where they sit across, and boxes side by side in a row or in a line of text.

use ore_core::document::{
    Atom, Backdrop, BackdropFit, Border, Cross, Frame, Justify, Length, Look, Margin, Px, Row, Side, VerticalAlign,
};
use ore_ui::space;
use rune::{Color, El, SurfaceFit, col, el, row};

use super::pictures::Shown;
use super::{Page, Setting, corners, paint, placed};
use crate::Source;

impl<H: 'static, S: Source<H>> Page<'_, H, S> {
    /// A box the page drew round blocks, placed across the column by its margins; pressing it
    /// goes where its link does when the whole box is one.
    pub(super) fn frame(&self, frame: &Frame, setting: Setting) -> El {
        let narrow = narrow(&frame.look);
        placed(self.framed(frame, setting, true), &frame.look, setting, narrow)
    }

    /// `frame` drawn: its blocks inside the box it looks like, `stretched` across a column or as
    /// wide as its content.
    pub(super) fn framed(&self, frame: &Frame, setting: Setting, stretched: bool) -> El {
        let look = &frame.look;
        let sizing = Sizing::of(look, stretched);
        let element = self.dressed(col(), look, setting);
        let element = self.stacked(element, &frame.blocks, setting.within(look).inside(look, sizing));
        let element = sized(element, look, sizing);
        match &frame.link {
            Some(href) => self.pressable(element, href.to_string(), href),
            None => element,
        }
    }

    /// Boxes side by side, as the page's flexible row lays them out.
    pub(super) fn row(&self, boxes: &Row, setting: Setting) -> El {
        let sizing = Sizing::of(&boxes.look, true);
        let inner = setting.within(&boxes.look).inside(&boxes.look, sizing);
        let mut line = self.dressed(row(), &boxes.look, setting);
        line = match boxes.justify {
            Justify::Start => line.justify_start(),
            Justify::Center => line.justify_center(),
            Justify::End => line.justify_end(),
            Justify::Between => line.justify_between(),
            Justify::Around => line.justify_around(),
            Justify::Evenly => line.justify_evenly(),
        };
        line = match boxes.cross {
            Cross::Stretch => line.items_stretch(),
            Cross::Start => line.items_start(),
            Cross::Center => line.items_center(),
            Cross::End => line.items_end(),
        };
        if boxes.wrap {
            line = line.flex_wrap();
        }
        // Auto margins share the room the boxes leave, which boxes that grow leave none of. Rune
        // has no auto margin, so each is a spacer that grows; the row's gap then goes between
        // the boxes themselves, so that a spacer doesn't double it.
        let spaced = boxes.items.iter().all(|item| item.look.grow == 0)
            && boxes
                .items
                .iter()
                .any(|item| item.look.margin_left == Margin::Auto || item.look.margin_right == Margin::Auto);
        let gap = boxes.gap.get();
        line = if spaced { line.gaps(gap, 0.0) } else { line.gap(gap) };
        for (n, item) in boxes.items.iter().enumerate() {
            if spaced && item.look.margin_left == Margin::Auto {
                line = line.child(spacer());
            }
            let mut element = self.item(item, inner);
            if spaced && n > 0 {
                element = element.ml(gap + margin(item.look.margin_left));
            }
            line = line.child(element);
            if spaced && item.look.margin_right == Margin::Auto {
                line = line.child(spacer());
            }
        }
        placed(sized(line, &boxes.look, sizing), &boxes.look, setting, narrow(&boxes.look))
    }

    /// One of a row's boxes: as wide as its content or as the page set it, growing by its share
    /// of the room left, giving way when the row is too narrow, and placed across the row as it
    /// says.
    fn item(&self, item: &Frame, setting: Setting) -> El {
        let look = &item.look;
        let mut element = self.framed(item, setting, false).ml(margin(look.margin_left)).mr(margin(look.margin_right));
        if look.grow > 0 {
            element = element.grow(f32::from(look.grow) / 100.0);
        }
        element = element.shrink();
        match look.cross {
            Some(Cross::Stretch) => element.self_stretch(),
            Some(Cross::Start) => element.self_start(),
            Some(Cross::Center) => element.self_center(),
            Some(Cross::End) => element.self_end(),
            None => element,
        }
    }

    /// Pictures and small boxes in a line of text, side by side and wrapping as words do, where
    /// the text's alignment puts its lines.
    pub(super) fn inline(&self, atoms: &[Atom], setting: Setting) -> El {
        let has_percent = atoms.iter().any(|atom| match atom {
            Atom::Image(image) => matches!(image.width, Some(Length::Percent(_))),
            Atom::Frame(frame) => matches!(frame.look.width, Some(Length::Percent(_))),
        });
        let gap = if has_percent { 0.0 } else { space::XS };
        let line = row().w_full().flex_wrap().items_end().gap(gap);
        let line = match setting.alignment.side {
            Side::Left => line.justify_start(),
            Side::Center => line.justify_center(),
            Side::Right => line.justify_end(),
        };
        line.children(atoms.iter().filter_map(|atom| match atom {
            Atom::Image(image) => self.picture(image, setting),
            Atom::Frame(frame) => {
                let look = &frame.look;
                let element = self
                    .framed(frame, setting, false)
                    .ml(margin(look.margin_left))
                    .mr(margin(look.margin_right))
                    .shrink();
                Some(match frame.vertical {
                    Some(VerticalAlign::Top) => element.self_start(),
                    Some(VerticalAlign::Middle) => element.self_center(),
                    Some(VerticalAlign::Bottom) => element.self_end(),
                    None => element,
                })
            }
        }))
    }

    /// `element`, an empty box for blocks, dressed as `look` draws it: its room inside, frame
    /// lines, corners, fill and the picture behind.
    pub(super) fn dressed(&self, element: El, look: &Look, setting: Setting) -> El {
        let [top, right, bottom, left] = look.padding.to_array().map(|side| side.get());
        let mut element = element.pt(top).pr(right).pb(bottom).pl(left);
        let rounded = corners(look, known_side(look));
        if rounded != [0.0; 4] {
            element = element.corners(rounded);
        }
        if let Some((widths, color)) = frame_lines(look, setting.ink) {
            element = element.border_sides(widths, color).border_layout();
        }
        if let Some(fill) = look.fill {
            element = element.fill(paint(fill));
        }
        match look.backdrop.and_then(|backdrop| self.backdrop(backdrop, rounded)) {
            Some(backdrop) => element.child(backdrop),
            None => element,
        }
    }

    /// The picture behind a box once it is here: under the box's blocks, across its whole room
    /// whatever the picture's own shape, so the box stays as tall as its blocks make it.
    fn backdrop(&self, backdrop: Backdrop, rounded: [f32; 4]) -> Option<El> {
        let Shown::Ready(picture) = self.shown(backdrop.source) else { return None };
        let layer = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).corners(rounded);
        Some(match backdrop.fit {
            BackdropFit::Cover => layer.pixels_fit(picture.pixels(), SurfaceFit::Fill),
            BackdropFit::Contain => layer.pixels_fit(picture.pixels(), SurfaceFit::Fit),
            BackdropFit::Tiled => layer.pixels_tile(picture.pixels(), picture.intrinsic_size()?),
        })
    }
}

/// `element` as wide as `sizing` keeps it and as tall as `look` sets it.
fn sized(element: El, look: &Look, sizing: Sizing) -> El {
    let element = sizing.apply(element);
    match look.height {
        Some(height) => element.min_h(height.get()),
        None => element,
    }
}

/// How wide a box is drawn, never wider than the room it is in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sizing {
    /// Across the room, as far as `most` points where it is kept to that.
    Fill { most: Option<f32> },
    /// A `share` of the room, kept to `most` points and at least `least`.
    Share { share: f32, most: Option<f32>, least: Option<f32> },
    /// As wide as what it holds, kept to `most` points and at least `least`.
    Content { most: Option<f32>, least: Option<f32> },
}

impl Sizing {
    /// How a box of `look` is sized, `stretched` across a column or as wide as its content.
    ///
    /// A box that fills the room as far as a width in points is kept to that width, or to its
    /// least width where that is wider, as on the web; the room still bounds it, so a least width
    /// wider than the room never pushes the box past it. A box as wide as what it holds, or a
    /// share of the room, keeps its least width as a floor.
    pub(super) fn of(look: &Look, stretched: bool) -> Self {
        let most = match look.max_width {
            Some(Length::Px(px)) => Some(px.get()),
            _ => None,
        };
        let least = look.min_width.map(Px::get);
        // Filling the room as far as `most`, where a least width wider than it wins.
        let fill =
            |most: Option<f32>| Self::Fill { most: most.map(|most| least.map_or(most, |least| most.max(least))) };
        match look.width {
            Some(Length::Px(px)) => fill(Some(most.map_or(px.get(), |most| most.min(px.get())))),
            Some(width) => Self::Share { share: width.fraction().unwrap_or(1.0), most, least },
            // A block of no width of its own fills its column, as far as its largest width; one in
            // a line or a row is as wide as what it holds.
            None if stretched => match look.max_width.and_then(Length::fraction) {
                Some(share) => Self::Share { share, most, least },
                None => fill(most),
            },
            None => Self::Content { most, least },
        }
    }

    /// `element` sized so.
    pub(super) fn apply(self, element: El) -> El {
        // Kept to `most` and at least `least`.
        let kept = |mut element: El, most: Option<f32>, least: Option<f32>| {
            if let Some(most) = most {
                element = element.max_w(most);
            }
            match least {
                Some(least) => element.min_w(least),
                None => element,
            }
        };
        match self {
            Self::Fill { most: Some(most) } => element.w_full().max_w(most),
            Self::Fill { most: None } => element.w_full(),
            Self::Share { share, most, least } => kept(element.w_frac(share), most, least),
            Self::Content { most, least } => kept(element, most, least),
        }
    }

    /// How wide the box is in a column the page made `room` points wide, as its widths say:
    /// `None` when they don't, the room being unknown or the box as wide as what it holds.
    pub(super) fn width(self, room: Option<f32>) -> Option<f32> {
        match self {
            Self::Fill { most } => match (room, most) {
                (Some(room), Some(most)) => Some(room.min(most)),
                (room, None) => room,
                (None, most) => most,
            },
            Self::Share { share, most, least } => room.map(|room| {
                let width = most.map_or(room * share, |most| (room * share).min(most));
                least.map_or(width, |least| width.max(least))
            }),
            Self::Content { .. } => None,
        }
    }
}

/// The room inside a box of `look` `width` points wide: what its padding and frame lines leave.
pub(super) fn room_inside(look: &Look, width: f32) -> f32 {
    (width - taken_across(look)).max(0.0)
}

/// What a box of `look` takes of its width before what it holds: its padding and frame lines,
/// left and right.
pub(super) fn taken_across(look: &Look) -> f32 {
    let [_, right, _, left] = look.padding.to_array().map(Px::get);
    let line = |border: Border| if border.shows() { border.width.get() } else { 0.0 };
    left + right + line(look.border.left) + line(look.border.right)
}

/// Whether `look` keeps its box narrower than the column can be, so its margins have room to
/// place it.
fn narrow(look: &Look) -> bool {
    look.width.is_some() || look.max_width.is_some()
}

/// The shorter of a box's sides when the page set them in points: what a corner's percentage is
/// a share of.
fn known_side(look: &Look) -> Option<f32> {
    let width = match look.width {
        Some(Length::Px(px)) => Some(px.get()),
        _ => None,
    };
    let height = look.height.map(|height| height.get());
    match (width, height) {
        (Some(width), Some(height)) => Some(width.min(height)),
        (side, None) | (None, side) => side,
    }
}

/// The widths of `look`'s frame lines, top first, and the one colour Rune draws them in: the
/// widest side's, the text's `ink` where the page gave it none. `None` when it draws none.
fn frame_lines(look: &Look, ink: Color) -> Option<([f32; 4], Color)> {
    let sides = look.border.to_array();
    let widths = sides.map(|side| if side.shows() { side.width.get() } else { 0.0 });
    let widest = sides.iter().zip(widths).filter(|(_, width)| *width > 0.0).max_by(|a, b| a.1.total_cmp(&b.1))?;
    Some((widths, widest.0.color.map_or(ink, paint)))
}

/// Vertical room taken by `look`'s padding and frame lines (top + bottom).
pub(super) fn taken_down(look: &Look) -> f32 {
    let [top, _, bottom, _] = look.padding.to_array().map(Px::get);
    let line = |border: Border| if border.shows() { border.width.get() } else { 0.0 };
    top + bottom + line(look.border.top) + line(look.border.bottom)
}

/// The room a margin in points keeps; an automatic one keeps none of its own.
pub(super) fn margin(margin: Margin) -> f32 {
    match margin {
        Margin::Px(px) => px.get(),
        Margin::None | Margin::Auto => 0.0,
    }
}

/// Room that grows to take its share of what a row leaves over, as an automatic margin does.
fn spacer() -> El {
    el().grow(1.0)
}
