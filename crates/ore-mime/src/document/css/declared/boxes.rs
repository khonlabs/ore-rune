//! How an element's box takes room and where it stands: its sizes, padding, margins, frame lines
//! and corners, and whether it is set to a side or placed out of the page's flow.

use ore_core::document::{Clear, Float, Line, Overflow};

use super::super::values::dimension;
use super::super::{Ink, four, number, split_outside, words};
use super::{Declared, Dimension};

/// How wide a frame line is where its page doesn't say: `medium`.
const MEDIUM: Dimension = Dimension::px(3.0);

/// One side's frame line, as declared.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct BorderSide {
    pub width: Option<Dimension>,
    pub stroke: Option<Stroke>,
    /// The text's own colour where it says none.
    pub ink: Option<Ink>,
}

impl BorderSide {
    /// `width [style] [colour]`, each at most once and in any order: what one leaves out starts
    /// over.
    fn parse(value: &str) -> Option<Self> {
        let mut side = Self::default();
        for word in words(value) {
            let (width, stroke, ink) = (width(word), Stroke::parse(word), Ink::parse(word));
            match (width, stroke, ink) {
                (Some(_), _, _) if side.width.is_none() => side.width = width,
                (_, Some(_), _) if side.stroke.is_none() => side.stroke = stroke,
                (_, _, Some(_)) if side.ink.is_none() => side.ink = ink,
                _ => return None,
            }
        }
        side.width.get_or_insert(MEDIUM);
        side.stroke.get_or_insert(Stroke::Nothing);
        Some(side)
    }

    /// Its line's width as declared, where it draws one.
    pub fn drawn(&self) -> Option<(Dimension, Line)> {
        match self.stroke {
            Some(Stroke::Line(line)) => Some((self.width.unwrap_or(MEDIUM), line)),
            Some(Stroke::Nothing) | None => None,
        }
    }
}

/// How a frame line is drawn, or that none is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stroke {
    Nothing,
    Line(Line),
}

impl Stroke {
    fn parse(word: &str) -> Option<Self> {
        Some(Self::Line(match word {
            "none" | "hidden" => return Some(Self::Nothing),
            "solid" => Line::Solid,
            "dashed" => Line::Dashed,
            "dotted" => Line::Dotted,
            "double" => Line::Double,
            "groove" => Line::Groove,
            "ridge" => Line::Ridge,
            "inset" => Line::Inset,
            "outset" => Line::Outset,
            _ => return None,
        }))
    }
}

/// What an element is placed by (`position`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Placement {
    /// Where the page's flow has it: `static`, and `sticky`, which moves only as a page scrolls.
    Flow,
    /// So far from there: `relative`.
    Itself,
    /// By the box around it, out of the flow: `absolute`, `fixed`.
    Around,
}

impl Declared {
    /// Applies `property`, whose value is `keyword` in lowercase, where it says how the element's
    /// box takes room: whether it does.
    pub(super) fn apply_box(&mut self, property: &str, keyword: &str) -> bool {
        let size = |into: &mut Option<Dimension>| *into = size(keyword).or(*into);
        let bound = |into: &mut Option<Dimension>| match keyword {
            "none" | "auto" => *into = None,
            _ => *into = self::size(keyword).or(*into),
        };
        match property {
            "width" | "inline-size" => size(&mut self.width),
            "height" | "block-size" => size(&mut self.height),
            "min-width" | "min-inline-size" => bound(&mut self.min_width),
            "max-width" | "max-inline-size" => bound(&mut self.max_width),
            "min-height" | "min-block-size" => bound(&mut self.min_height),
            "max-height" | "max-block-size" => bound(&mut self.max_height),
            "box-sizing" => {
                self.border_box = match keyword {
                    "border-box" => Some(true),
                    "content-box" => Some(false),
                    _ => self.border_box,
                }
            }
            "overflow" | "overflow-x" | "overflow-y" => {
                let each = words(keyword).into_iter().map(overflow).collect::<Option<Vec<_>>>();
                // What shows past one edge of a box cut at another is cut too.
                let widest = each.and_then(|each| each.into_iter().max_by_key(|overflow| *overflow as u8));
                self.overflow = match (property, widest) {
                    ("overflow", Some(overflow)) => Some(overflow),
                    (_, Some(overflow)) if overflow != Overflow::Shows => Some(overflow),
                    _ => self.overflow,
                }
            }
            "float" => {
                self.float = match keyword {
                    "left" | "inline-start" => Some(Some(Float::Left)),
                    "right" | "inline-end" => Some(Some(Float::Right)),
                    "none" => Some(None),
                    _ => self.float,
                }
            }
            "clear" => {
                self.clear = match keyword {
                    "left" | "inline-start" => Some(Clear::Left),
                    "right" | "inline-end" => Some(Clear::Right),
                    "both" => Some(Clear::Both),
                    "none" => Some(Clear::Nothing),
                    _ => self.clear,
                }
            }
            "position" => {
                self.position = match keyword {
                    "static" | "sticky" => Some(Placement::Flow),
                    "relative" => Some(Placement::Itself),
                    "absolute" | "fixed" => Some(Placement::Around),
                    _ => self.position,
                }
            }
            "z-index" => {
                self.layer = match number(keyword) {
                    Some(layer) => Some(layer as i16),
                    None if keyword == "auto" => None,
                    None => self.layer,
                }
            }
            _ => return self.apply_sides(property, keyword),
        }
        true
    }

    /// The properties a box has one of for each side.
    fn apply_sides(&mut self, property: &str, keyword: &str) -> bool {
        if let Some(sides) = property.strip_prefix("padding").and_then(sides) {
            let room = |word: &str| dimension(word).filter(|room| room.is_length() && !room.is_negative());
            set(&mut self.padding, sides, keyword, room);
        } else if let Some(sides) = property.strip_prefix("margin").and_then(sides) {
            set(&mut self.margin, sides, keyword, offset);
        } else if let Some(sides) = property.strip_prefix("inset").and_then(sides).or_else(|| side(property)) {
            set(&mut self.inset, sides, keyword, offset);
        } else if let Some(name) = property.strip_prefix("border") {
            self.apply_border(name, keyword);
        } else {
            return false;
        }
        true
    }

    /// `border` and those of its properties whose names go on with `name`.
    fn apply_border(&mut self, name: &str, keyword: &str) {
        if let Some(corners) = name.strip_suffix("-radius").and_then(corners) {
            // An oval corner is drawn round by its first radius.
            let across = split_outside(keyword, '/').next().unwrap_or(keyword);
            set(&mut self.radius, corners, across, size);
            return;
        }
        let part = ["-width", "-style", "-color"].into_iter().find(|part| name.ends_with(part));
        let Some(sides) = sides(name.strip_suffix(part.unwrap_or_default()).unwrap_or(name)) else { return };
        match part {
            Some("-width") => {
                let mut widths = self.border.map(|side| side.width);
                set(&mut widths, sides, keyword, width);
                self.border.iter_mut().zip(widths).for_each(|(side, width)| side.width = width);
            }
            Some("-style") => {
                let mut strokes = self.border.map(|side| side.stroke);
                set(&mut strokes, sides, keyword, Stroke::parse);
                self.border.iter_mut().zip(strokes).for_each(|(side, stroke)| side.stroke = stroke);
            }
            Some(_) => {
                let mut inks = self.border.map(|side| side.ink);
                set(&mut inks, sides, keyword, Ink::parse);
                self.border.iter_mut().zip(inks).for_each(|(side, ink)| side.ink = ink);
            }
            None => {
                let Some(border) = BorderSide::parse(keyword) else { return };
                sides.iter().for_each(|&side| self.border[side] = border);
            }
        }
    }
}

/// Sets `sides` of `into` to the words of `value`, one for all of them or one for each as CSS lists
/// them, where `read` reads every word.
fn set<T: Copy>(into: &mut [Option<T>; 4], sides: &[usize], value: &str, read: impl Fn(&str) -> Option<T>) {
    let Some(values) = words(value).into_iter().map(read).collect::<Option<Vec<T>>>() else { return };
    let each = match (sides.len(), values.as_slice()) {
        (4, values) => four(values).map(|all| all.to_vec()),
        (_, &[all]) => Some(vec![all; sides.len()]),
        (2, &[first, second]) => Some(vec![first, second]),
        _ => None,
    };
    for (&side, value) in sides.iter().zip(each.into_iter().flatten()) {
        into[side] = Some(value);
    }
}

/// The sides, of top, right, bottom and left, that a property is of whose name ends in `ending`. A
/// line's start is taken for the left, as most pages run.
fn sides(ending: &str) -> Option<&'static [usize]> {
    Some(match ending {
        "" => &[0, 1, 2, 3],
        "-block" => &[0, 2],
        "-inline" => &[3, 1],
        "-block-start" | "-before" => &[0],
        "-block-end" | "-after" => &[2],
        "-inline-start" | "-start" => &[3],
        "-inline-end" | "-end" => &[1],
        _ => return ending.strip_prefix('-').and_then(side),
    })
}

fn side(name: &str) -> Option<&'static [usize]> {
    Some(match name {
        "top" => &[0],
        "right" => &[1],
        "bottom" => &[2],
        "left" => &[3],
        _ => return None,
    })
}

/// The corners, of top left, top right, bottom right and bottom left, a radius is of.
fn corners(ending: &str) -> Option<&'static [usize]> {
    Some(match ending {
        "" => &[0, 1, 2, 3],
        "-top-left" | "-start-start" => &[0],
        "-top-right" | "-start-end" => &[1],
        "-bottom-right" | "-end-end" => &[2],
        "-bottom-left" | "-end-start" => &[3],
        _ => return None,
    })
}

/// How long a side of a box is, never less than nothing.
fn size(word: &str) -> Option<Dimension> {
    dimension(word).filter(|size| !size.is_negative())
}

/// Room beside a box, which may be what is left over or less than nothing.
fn offset(word: &str) -> Option<Dimension> {
    dimension(word).filter(|room| room.is_length() || *room == Dimension::Auto)
}

fn width(word: &str) -> Option<Dimension> {
    match word {
        "thin" => Some(Dimension::px(1.0)),
        "medium" => Some(MEDIUM),
        "thick" => Some(Dimension::px(5.0)),
        _ => size(word).filter(|width| width.is_length()),
    }
}

fn overflow(word: &str) -> Option<Overflow> {
    match word {
        "visible" => Some(Overflow::Shows),
        "hidden" | "clip" => Some(Overflow::Hidden),
        "auto" | "scroll" | "overlay" => Some(Overflow::Scrolls),
        _ => None,
    }
}
