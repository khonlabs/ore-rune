//! What an element's text comes to: its style, set from the text's around it and what the element
//! declares, and with it everything else a box passes down to what it holds.

use std::collections::HashMap;
use std::rc::Rc;

use ore_core::document::{
    Alignment, Case, Color, ColorScheme, Direction, FamilyId, Href, Length, LineHeight, Marker, Px, READING, Side,
    Style, VerticalAlign, Weight, Window,
};

use super::super::css::{
    CaseValue, Declared, Dimension, FamilyValue, FontSize, Ink, LayerPaint, LineValue, Scale, VerticalValue,
    WeightValue, WhiteSpace,
};
use super::super::flow::LinesKind;
use super::cascade::CellHints;

/// The most lists of typefaces a document names: far more than any page needs.
const MAX_FAMILIES: usize = 64;

/// How much larger than the text around it each level of heading is set.
const HEADINGS: [f32; 6] = [2.0, 1.5, 1.17, 1.0, 0.83, 0.67];

/// What an element passes down to what it holds.
#[derive(Clone, Debug)]
pub(super) struct Computed {
    /// Its text's.
    pub style: Style,
    /// The style of the box its lines fill: an inline element's lines are its parent's.
    pub base: Style,
    /// How large its text is, in pixels.
    pub font: f32,
    /// Its small letters are drawn as small capitals.
    pub small_caps: bool,
    pub kind: LinesKind,
    pub white_space: WhiteSpace,
    pub alignment: Alignment,
    pub direction: Direction,
    pub indent: Length,
    /// What stands before the items of the lists in it, where the page says.
    pub marker: Option<Marker>,
    pub inside: bool,
    pub link: Option<Rc<Href>>,
    /// A box round it goes to that link already.
    pub is_link_boxed: bool,
    /// Its colour, which its frame lines and shadows take too, and what fills its letters where that
    /// is another.
    pub color: Option<Color>,
    letter_ink: Option<Color>,
    /// The colour the lines under, through and over its text were first drawn in.
    line_ink: Option<Color>,
    /// What the nearest table around it asks of its cells.
    pub cells: CellHints,
}

impl Default for Computed {
    /// A page's own, before any element of it: the reader's.
    fn default() -> Self {
        Self {
            style: Style::default(),
            base: Style::default(),
            font: READING,
            small_caps: false,
            kind: LinesKind::default(),
            white_space: WhiteSpace::default(),
            alignment: Alignment::default(),
            direction: Direction::default(),
            indent: Length::ZERO,
            marker: None,
            inside: false,
            link: None,
            is_link_boxed: false,
            color: None,
            letter_ink: None,
            line_ink: None,
            cells: CellHints::default(),
        }
    }
}

/// How an element's box stands to the text around it, for what that text passes down to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Standing {
    /// In its lines, or on lines of its own under it.
    Inline,
    Block,
    /// Apart from its lines: in one as a whole, set to a side, or placed. The lines under and
    /// through the text around it aren't drawn through it.
    Apart,
}

/// How large a small capital is, by the size of the text it is in.
const SMALL_CAPITAL: f32 = 0.7;

impl Computed {
    /// How a letter of its text that has a capital is set where its small letters are small capitals.
    pub fn small_capital(&self) -> Style {
        Style { size: Some(Px::new(self.font * SMALL_CAPITAL)), case: Some(Case::Upper), ..self.style }
    }

    /// What its lengths are measured by, in `window`.
    pub fn scale(&self, window: Window) -> Scale {
        Scale { font: self.font, window: window_width(window) }
    }

    /// What element `name`, which declares `declared` and stands as `standing` in this one, passes
    /// down, `link` being the one it opens.
    pub fn inside(
        &self,
        name: &str,
        declared: &Declared,
        standing: Standing,
        link: Option<Rc<Href>>,
        window: Window,
        families: &mut Families,
    ) -> Self {
        let opens_link = link.is_some();
        let mut inside = self.clone();
        if opens_link {
            (inside.link, inside.is_link_boxed) = (link, false);
        }
        inside.size(name, declared, window);
        let scale = inside.scale(window);
        let style = &mut inside.style;
        if standing != Standing::Inline {
            style.raised = Px::ZERO;
        }
        if standing == Standing::Apart {
            (style.underline, style.strike, style.overline, style.rule) = (false, false, false, None);
            style.unlined = self.link.is_some();
        }
        match declared.weight {
            Some(WeightValue::Of(weight)) => style.weight = Weight(weight),
            Some(WeightValue::Bolder) => {
                style.weight = match style.weight.0 {
                    ..350 => Weight::NORMAL,
                    350..550 => Weight::BOLD,
                    heavy => Weight(heavy.max(900)),
                }
            }
            Some(WeightValue::Lighter) => {
                style.weight = match style.weight.0 {
                    light @ ..550 => Weight(light.min(100)),
                    550..750 => Weight::NORMAL,
                    _ => Weight::BOLD,
                }
            }
            None => {}
        }
        style.italic = declared.italic.unwrap_or(style.italic);
        inside.small_caps = declared.small_caps.unwrap_or(inside.small_caps);
        if let Some(family) = &declared.family {
            (style.code, style.family) = (family.mono, families.id(family));
        }
        match declared.line {
            Some(LineValue::Normal) => style.line = None,
            Some(LineValue::Times(times)) => style.line = Some(LineHeight::times(times)),
            Some(LineValue::Of(line)) => {
                let px = line.length(scale).map(|line| line.of(scale.font));
                style.line = px.map(|px| LineHeight::Px(Px::new(px.max(0.0)))).or(style.line);
            }
            None => {}
        }
        if let Some(case) = declared.case {
            style.case = match case {
                CaseValue::AsWritten => None,
                CaseValue::Upper => Some(Case::Upper),
                CaseValue::Lower => Some(Case::Lower),
                CaseValue::Words => Some(Case::Words),
            };
        }
        style.split = declared.split.unwrap_or(style.split);
        let room = |room: Option<Dimension>, around: Px| {
            room.map_or(around, |room| Px::new(room.length(scale).map_or(0.0, |room| room.of(scale.font))))
        };
        (style.tracking, style.spacing) = (room(declared.letters, style.tracking), room(declared.words, style.spacing));
        if standing == Standing::Inline {
            style.raised = Px::new(style.raised.get() + raised(declared.vertical, self.font, scale));
        }
        inside.ink(declared, opens_link, window.scheme);
        inside.kind = match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => LinesKind::Heading(name.as_bytes()[1] - b'0'),
            "pre" | "listing" => LinesKind::Preformatted,
            _ => inside.kind,
        };
        inside.white_space = declared.white_space.unwrap_or(inside.white_space);
        inside.direction = declared.direction.unwrap_or(inside.direction);
        inside.alignment = declared.align.unwrap_or(match name {
            // A table takes no alignment of boxes from what it is in, and a heading cell is in the
            // middle where nothing around it says otherwise.
            "table" if inside.alignment.boxes => Alignment::default(),
            "th" if inside.alignment == Alignment::default() => Alignment::of_lines(Side::Center),
            _ => inside.alignment,
        });
        inside.indent = declared.indent.and_then(|indent| indent.length(scale)).unwrap_or(inside.indent);
        inside.marker = declared.marker.or(match name {
            "ul" | "ol" | "menu" | "dir" => None,
            _ => inside.marker,
        });
        inside.inside = declared.inside.unwrap_or(inside.inside);
        if standing != Standing::Inline {
            inside.base = inside.style;
        }
        inside
    }

    /// Sets how large the text is: unset, it stays the reader's own, or its heading's.
    fn size(&mut self, name: &str, declared: &Declared, window: Window) {
        let around = self.font;
        let by = Scale { font: around, window: window_width(window) };
        let level = name.strip_prefix('h').and_then(|level| level.parse::<usize>().ok());
        let heading = level.and_then(|level| HEADINGS.get(level.wrapping_sub(1)));
        // The size where the page sets one, unless that is the one the text has anyway.
        let set = match (declared.font_size, heading) {
            (Some(FontSize::Of(size)), _) => {
                self.font = size.length(by).map_or(around, |size| size.of(around)).max(0.0);
                let is_same = heading.is_none() && size.is_relative() && (self.font - around).abs() < 0.001;
                (!is_same).then_some(self.font)
            }
            (Some(FontSize::Times(times)), _) => {
                self.font = around * times;
                Some(self.font)
            }
            (Some(FontSize::Reading(share)), _) => {
                self.font = READING * share;
                // A run that says nothing of its size is as large as its block, not as the reader's own.
                let is_own = self.base.size.is_none() && !matches!(self.kind, LinesKind::Heading(_));
                if share == 1.0 && heading.is_none() && is_own {
                    self.style.size = None;
                    return;
                }
                Some(self.font)
            }
            // Its kind says how large a heading is among text of the reader's own size.
            (None, Some(times)) => {
                self.font = around * times;
                (self.style.size.is_some() || around != READING).then_some(self.font)
            }
            (None, None) => None,
        };
        self.style.size = set.map(Px::new).or(self.style.size);
    }

    /// Sets the colours of the text, of a link where it `opens_link`, and the lines drawn under,
    /// through and over it: one an element draws goes on through everything in its lines, in its
    /// own colour.
    fn ink(&mut self, declared: &Declared, opens_link: bool, scheme: ColorScheme) {
        let is_link = self.link.is_some();
        self.color = match declared.color {
            // In a link, no colour is the reader's for links, not for the words around it.
            Some(ink) => ink.used(scheme, self.color).or((is_link && ink != Ink::Link).then(|| canvas_ink(scheme))),
            None if opens_link => self.color.or(Some(canvas_ink(scheme))),
            None => self.color,
        };
        if let Some(ink) = declared.letter_ink {
            self.letter_ink = if ink == Ink::Text { None } else { ink.used(scheme, self.color) };
        }
        let mut letters = self.letter_ink.or(self.color);
        // What is painted behind the letters alone is their colour, or the first of its colours.
        if declared.clips_to_text {
            let blend = declared.layers.iter().find_map(|paint| match paint {
                LayerPaint::Blend(blend) => blend.first(),
                _ => None,
            });
            let fill = blend.or(declared.background).and_then(|ink| ink.used(scheme, self.color));
            letters = fill.filter(|fill| !fill.is_clear()).or(letters);
            self.letter_ink = letters;
        }
        let style = &mut self.style;
        style.color = letters;
        let mut draws = false;
        if opens_link {
            // The line under a link is the reader's to draw, unless the page takes it away.
            style.unlined = declared.underline != Some(true);
            draws = !style.unlined;
        } else if declared.underline == Some(true) {
            (style.underline, draws) = (true, true);
        }
        for (drawn, said) in [(&mut style.strike, declared.strike), (&mut style.overline, declared.overline)] {
            if said == Some(true) {
                (*drawn, draws) = (true, true);
            }
        }
        if draws {
            self.line_ink = declared.rule.and_then(|ink| ink.used(scheme, style.color)).or(style.color);
        }
        let is_drawn = style.underline || style.strike || style.overline || self.link.is_some() && !style.unlined;
        style.rule = self.line_ink.filter(|ink| is_drawn && Some(*ink) != style.color);
    }
}

/// The colour a browser writes in where a page says nothing of it, in a window of `scheme`.
fn canvas_ink(scheme: ColorScheme) -> Color {
    match scheme {
        ColorScheme::Light => Color::BLACK,
        ColorScheme::Dark => Color::WHITE,
    }
}

fn window_width(window: Window) -> f32 {
    window.width.get()
}

/// How far above the baseline of text `around` pixels large an inline element's is.
fn raised(vertical: Option<VerticalValue>, around: f32, scale: Scale) -> f32 {
    match vertical {
        Some(VerticalValue::At(VerticalAlign::Sub)) => -(around / 5.0 + 1.0),
        Some(VerticalValue::At(VerticalAlign::Super)) => around / 3.0 + 1.0,
        // A share is of its line's height.
        Some(VerticalValue::Raised(up)) => up.length(scale).map_or(0.0, |up| up.of(scale.font * 1.2)),
        Some(VerticalValue::At(_)) | None => 0.0,
    }
}

/// The lists of typefaces a page's text names, each once.
#[derive(Debug, Default)]
pub(super) struct Families {
    lists: Vec<String>,
    ids: HashMap<String, FamilyId>,
}

impl Families {
    /// Naming on from `lists`.
    pub fn on_from(lists: Vec<String>) -> Self {
        let ids = lists.iter().cloned().zip((0..).map(FamilyId)).collect();
        Self { lists, ids }
    }

    /// The place of `family` in the list, added there the first time it is named: `None` for one
    /// that names nothing, and once there are too many others.
    fn id(&mut self, family: &FamilyValue) -> Option<FamilyId> {
        if family.list.is_empty() {
            return None;
        }
        if let Some(id) = self.ids.get(&family.list) {
            return Some(*id);
        }
        if self.lists.len() >= MAX_FAMILIES {
            return None;
        }
        let id = FamilyId(self.lists.len() as u16);
        self.lists.push(family.list.clone());
        self.ids.insert(family.list.clone(), id);
        Some(id)
    }

    pub fn lists(&self) -> &[String] {
        &self.lists
    }
}
