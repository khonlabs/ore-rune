//! The values every property takes: `inherit`, `initial`, `unset` and `revert`.

use ore_core::document::{Alignment, Direction, Marker, Split};

use super::{
    Around, BorderSide, CaseValue, Declared, Dimension, Display, FamilyValue, FontSize, Ink, LineValue, Scale,
    WeightValue, WhiteSpace,
};

impl Declared {
    /// Applies one declaration whose value is one every property takes: whether it is.
    pub(super) fn apply_wide(&mut self, property: &str, value: &str, around: Around<'_>) -> bool {
        const WIDE: [&str; 5] = ["inherit", "initial", "unset", "revert", "revert-layer"];
        let Some(wide) = WIDE.into_iter().find(|wide| value.eq_ignore_ascii_case(wide)) else { return false };
        let from = match wide {
            // What passes down does where an element says nothing of it.
            "inherit" if !inherits(property) => around.parent.settled(around.by),
            "inherit" | "unset" => Self::unset(),
            "initial" => Self::initial(),
            _ => (around.defaults)(),
        };
        self.take(property.strip_prefix("-webkit-").unwrap_or(property), &from);
        true
    }

    /// Every property as CSS starts it out, where that isn't what saying nothing of it means: those
    /// that pass down say nothing, but for a size, which a heading's kind says otherwise.
    fn unset() -> Self {
        Self {
            font_size: Some(FontSize::Of(Dimension::em(1.0))),
            display: Some(Display::Inline),
            margin: [Some(Dimension::ZERO); 4],
            padding: [Some(Dimension::ZERO); 4],
            ..Self::default()
        }
    }

    /// Every property as CSS starts it out, those that pass down included.
    fn initial() -> Self {
        Self {
            color: Some(Ink::Reader),
            letter_ink: Some(Ink::Text),
            font_size: Some(FontSize::Reading(1.0)),
            weight: Some(WeightValue::Of(400)),
            italic: Some(false),
            small_caps: Some(false),
            family: Some(FamilyValue { list: String::new(), mono: false }),
            white_space: Some(WhiteSpace::Normal),
            align: Some(Alignment::default()),
            direction: Some(Direction::LeftToRight),
            indent: Some(Dimension::ZERO),
            line: Some(LineValue::Normal),
            letters: Some(Dimension::ZERO),
            words: Some(Dimension::ZERO),
            split: Some(Split::Longer),
            case: Some(CaseValue::AsWritten),
            marker: Some(Marker::Disc),
            inside: Some(false),
            spacing: Some([Dimension::ZERO; 2]),
            collapse: Some(false),
            ..Self::unset()
        }
    }

    /// What an element inside has where it says `inherit`: its lengths as they came to `by` this
    /// element's own text.
    fn settled(&self, by: Scale) -> Self {
        let settled = |length: Option<Dimension>| length.map(|length| length.settled(by));
        let border = |side: BorderSide| BorderSide { width: settled(side.width), ..side };
        Self {
            width: settled(self.width),
            min_width: settled(self.min_width),
            max_width: settled(self.max_width),
            height: settled(self.height),
            min_height: settled(self.min_height),
            max_height: settled(self.max_height),
            padding: self.padding.map(settled),
            margin: self.margin.map(settled),
            border: self.border.map(border),
            radius: self.radius.map(settled),
            inset: self.inset.map(settled),
            gap: self.gap.map(settled),
            basis: settled(self.basis),
            ..self.clone()
        }
    }

    /// Takes what `from` says of `property`, that it says nothing included.
    fn take(&mut self, property: &str, from: &Self) {
        const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];
        const CORNERS: [&str; 4] = ["top-left", "top-right", "bottom-right", "bottom-left"];
        let of = |names: [&str; 4], part: &str| names.iter().position(|name| *name == part);
        let from = from.clone();
        match property {
            // Which way its lines run is no part of it.
            "all" => *self = Self { direction: self.direction, ..from },
            "display" => self.display = from.display,
            "visibility" => self.visibility_hidden = from.visibility_hidden,
            "opacity" => self.opacity = from.opacity,
            "color" => self.color = from.color,
            "text-fill-color" => self.letter_ink = from.letter_ink,
            "background-color" => self.background = from.background,
            "background-image" => self.layers = from.layers,
            "background" => {
                (self.background, self.layers) = (from.background, from.layers);
                self.layer_sizes = from.layer_sizes;
                self.layer_places = from.layer_places;
                self.layer_repeats = from.layer_repeats;
            }
            "box-shadow" => self.shadows = from.shadows,
            "font-size" => self.font_size = from.font_size,
            "font-weight" => self.weight = from.weight,
            "font-style" => self.italic = from.italic,
            "font-variant" | "font-variant-caps" => self.small_caps = from.small_caps,
            "font-family" => self.family = from.family,
            "font" => {
                (self.font_size, self.weight, self.italic) = (from.font_size, from.weight, from.italic);
                (self.family, self.line, self.small_caps) = (from.family, from.line, from.small_caps);
            }
            "text-decoration" | "text-decoration-line" => {
                (self.underline, self.strike, self.overline) = (from.underline, from.strike, from.overline);
            }
            "text-decoration-color" => self.rule = from.rule,
            "white-space" | "text-wrap" => self.white_space = from.white_space,
            "text-align" => self.align = from.align,
            "direction" => self.direction = from.direction,
            "text-indent" => self.indent = from.indent,
            "line-height" => self.line = from.line,
            "letter-spacing" => self.letters = from.letters,
            "word-spacing" => self.words = from.words,
            "word-break" | "overflow-wrap" | "word-wrap" => self.split = from.split,
            "text-transform" => self.case = from.case,
            "vertical-align" => self.vertical = from.vertical,
            "list-style" => (self.marker, self.inside) = (from.marker, from.inside),
            "list-style-type" => self.marker = from.marker,
            "list-style-position" => self.inside = from.inside,
            "width" => self.width = from.width,
            "min-width" => self.min_width = from.min_width,
            "max-width" => self.max_width = from.max_width,
            "height" => self.height = from.height,
            "min-height" => self.min_height = from.min_height,
            "max-height" => self.max_height = from.max_height,
            "box-sizing" => self.border_box = from.border_box,
            "overflow" | "overflow-x" | "overflow-y" => self.overflow = from.overflow,
            "float" => self.float = from.float,
            "clear" => self.clear = from.clear,
            "position" => self.position = from.position,
            "z-index" => self.layer = from.layer,
            "padding" => self.padding = from.padding,
            "margin" => self.margin = from.margin,
            "border" => self.border = from.border,
            "border-radius" => self.radius = from.radius,
            "flex" => (self.grow, self.shrink, self.basis) = (from.grow, from.shrink, from.basis),
            "gap" => self.gap = from.gap,
            "border-spacing" => self.spacing = from.spacing,
            "border-collapse" => self.collapse = from.collapse,
            _ => {
                let part = |prefix: &str| property.strip_prefix(prefix);
                if let Some(side) = part("padding-").and_then(|name| of(SIDES, name)) {
                    self.padding[side] = from.padding[side];
                } else if let Some(side) = part("margin-").and_then(|name| of(SIDES, name)) {
                    self.margin[side] = from.margin[side];
                } else if let Some(side) = of(SIDES, property) {
                    self.inset[side] = from.inset[side];
                } else if let Some(name) = part("border-") {
                    let corner = name.strip_suffix("-radius").and_then(|name| of(CORNERS, name));
                    if let Some(corner) = corner {
                        self.radius[corner] = from.radius[corner];
                    } else {
                        self.take_border(name, &from);
                    }
                }
            }
        }
    }

    /// Takes the part of its frame lines a property names after `border-`: a side's (`top`), every
    /// side's `width`, `style` or `color`, or one of a side's (`top-color`).
    fn take_border(&mut self, name: &str, from: &Self) {
        let (side, part) = match name.rsplit_once('-') {
            Some((side, part)) => (side, part),
            None if matches!(name, "width" | "style" | "color") => ("", name),
            None => (name, ""),
        };
        for (place, known) in ["top", "right", "bottom", "left"].into_iter().enumerate() {
            if !side.is_empty() && side != known {
                continue;
            }
            let (into, from) = (&mut self.border[place], from.border[place]);
            match part {
                "" => *into = from,
                "width" => into.width = from.width,
                "style" => into.stroke = from.stroke,
                "color" => into.ink = from.ink,
                _ => {}
            }
        }
    }
}

/// Whether what an element says nothing of in `property` it has from the element around it.
fn inherits(property: &str) -> bool {
    matches!(
        property,
        "color"
            | "text-fill-color"
            | "visibility"
            | "white-space"
            | "text-wrap"
            | "text-align"
            | "text-indent"
            | "text-transform"
            | "direction"
            | "line-height"
            | "letter-spacing"
            | "word-spacing"
            | "word-break"
            | "overflow-wrap"
            | "word-wrap"
            | "border-spacing"
            | "border-collapse"
    ) || property.starts_with("font")
        || property.starts_with("list-style")
}
