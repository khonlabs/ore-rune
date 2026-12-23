//! How text is set: its size, weight and typefaces, its lines, the room in them, and what becomes of
//! its spaces.

use ore_core::document::{Alignment, Direction, Marker, Side, Split, VerticalAlign};

use super::super::values::dimension;
use super::super::{Ink, function, number, split_outside, words};
use super::{Declared, Dimension};

/// How large an element's text is, as declared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FontSize {
    /// `em` and a share are of the size of the text around it.
    Of(Dimension),
    /// Times the size of the text around it (`larger`).
    Times(f32),
    /// Times the reader's own size (`small`, `x-large`).
    Reading(f32),
}

/// How heavy an element's text is, as declared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WeightValue {
    Of(u16),
    /// Than the text around it.
    Bolder,
    Lighter,
}

impl WeightValue {
    pub const BOLD: Self = Self::Of(700);
}

/// The typefaces an element's text is set in, as declared: those it would have, first to last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FamilyValue {
    /// Apart by `, `, without their quotes.
    pub list: String,
    /// Whether they are fixed-width.
    pub mono: bool,
}

impl FamilyValue {
    /// The longest list kept, in bytes.
    const MOST: usize = 512;

    /// `None` for what is no list of names, each in quotes or of words CSS takes for one.
    pub fn parse(value: &str) -> Option<Self> {
        let mut names: Vec<String> = Vec::new();
        for family in split_outside(value, ',') {
            let family = family.trim();
            let quoted = ['"', '\''].into_iter().find_map(|quote| family.strip_prefix(quote)?.strip_suffix(quote));
            let mut words = quoted.unwrap_or(family).split_ascii_whitespace().peekable();
            if words.peek().is_none() || quoted.is_none() && !words.clone().all(is_identifier) {
                return None;
            }
            names.push(words.collect::<Vec<_>>().join(" "));
        }
        let mut length = 0;
        names.retain(|name| {
            length += name.len() + 2;
            length <= Self::MOST
        });
        Some(Self { mono: is_fixed_width(&names), list: names.join(", ") })
    }
}

/// Whether `word` is one CSS takes for a name.
fn is_identifier(word: &str) -> bool {
    let starts = |c: char| c.is_ascii_alphabetic() || matches!(c, '_' | '\\') || !c.is_ascii();
    word.strip_prefix('-').unwrap_or(word).starts_with(|c| starts(c) || c == '-')
        && word.chars().all(|c| starts(c) || c.is_ascii_digit() || c == '-')
}

/// Whether typefaces are fixed-width: as the kind they name last says or, where they name none,
/// as the first of them is.
fn is_fixed_width(names: &[String]) -> bool {
    const KINDS: [&str; 7] = ["serif", "sans-serif", "cursive", "fantasy", "system-ui", "ui-sans-serif", "ui-serif"];
    const FACES: [&str; 6] = ["courier", "consolas", "menlo", "monaco", "lucida console", "monospace"];
    let is_kind =
        |name: &&String| KINDS.iter().chain(&["monospace", "ui-monospace"]).any(|kind| name.eq_ignore_ascii_case(kind));
    match names.iter().rfind(is_kind) {
        Some(kind) => kind.to_ascii_lowercase().ends_with("monospace"),
        None => names.first().is_some_and(|name| FACES.iter().any(|face| name.to_ascii_lowercase().contains(face))),
    }
}

/// How tall an element's lines are, as declared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LineValue {
    /// The text's own: what the reader sets.
    Normal,
    Times(f32),
    /// `em` and a share are of the element's own text.
    Of(Dimension),
}

/// The case an element's text is drawn in, as declared (`text-transform`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaseValue {
    /// `none`, and the transforms that change no case (`full-width`).
    AsWritten,
    Upper,
    Lower,
    Words,
}

/// Where an element sits down its line or its row, as declared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum VerticalValue {
    At(VerticalAlign),
    /// So far above the line's baseline; a share is of the line's height.
    Raised(Dimension),
}

/// What becomes of the spaces and line ends in an element's text, and where its lines may break
/// (`white-space`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum WhiteSpace {
    /// Spaces run together, and lines break where they must: `normal`.
    #[default]
    Normal,
    /// Spaces run together, and lines break only where written: `nowrap`.
    Unbroken,
    /// Spaces and line ends kept, and lines break only where written: `pre`.
    Kept,
    /// Spaces and line ends kept, and lines break where they must too: `pre-wrap`, `break-spaces`.
    KeptWrapping,
    /// Spaces run together, but line ends kept: `pre-line`.
    LinesKept,
}

impl WhiteSpace {
    /// Whether spaces are kept as written.
    pub(crate) fn keeps_spaces(self) -> bool {
        matches!(self, Self::Kept | Self::KeptWrapping)
    }

    /// Whether line ends are kept as written.
    pub(crate) fn keeps_lines(self) -> bool {
        matches!(self, Self::Kept | Self::KeptWrapping | Self::LinesKept)
    }

    /// Whether lines break where they must, as well as where written.
    pub(crate) fn wraps(self) -> bool {
        matches!(self, Self::Normal | Self::KeptWrapping | Self::LinesKept)
    }
}

impl Declared {
    /// Applies `property`, whose value is `value` as written and `keyword` in lowercase, where it
    /// says how text is set: whether it does.
    pub(super) fn apply_text(&mut self, property: &str, value: &str, keyword: &str) -> bool {
        match property {
            "color" => self.color = Ink::parse(keyword).or(self.color),
            "text-fill-color" => self.letter_ink = Ink::parse(keyword).or(self.letter_ink),
            "font-size" => self.font_size = font_size(keyword).or(self.font_size),
            "font-weight" => self.weight = weight(keyword).or(self.weight),
            "font-style" => {
                self.italic = match keyword {
                    "normal" => Some(false),
                    _ if keyword == "italic" || keyword.starts_with("oblique") => Some(true),
                    _ => self.italic,
                }
            }
            "font-family" => self.family = FamilyValue::parse(value).or(self.family.take()),
            "font-variant" | "font-variant-caps" => {
                self.small_caps = Some(keyword.split_ascii_whitespace().any(|word| word == "small-caps"));
            }
            "font" => self.font_shorthand(value, keyword),
            "text-decoration" | "text-decoration-line" => self.lines_drawn(keyword, property == "text-decoration"),
            "text-decoration-color" => self.rule = Ink::parse(keyword).or(self.rule),
            "white-space" => self.white_space = white_space(keyword).or(self.white_space),
            "text-wrap" | "text-wrap-mode" => {
                let keeps = self.white_space.is_some_and(WhiteSpace::keeps_spaces);
                self.white_space = match (keyword, keeps) {
                    ("nowrap", true) => Some(WhiteSpace::Kept),
                    ("nowrap", false) => Some(WhiteSpace::Unbroken),
                    (_, _) => self.white_space,
                }
            }
            "word-break" => {
                self.split = match keyword {
                    "normal" | "keep-all" => Some(Split::Longer),
                    "break-word" => Some(Split::Anywhere),
                    "break-all" => Some(Split::Letters),
                    _ => self.split,
                }
            }
            "overflow-wrap" | "word-wrap" | "line-break" if keyword == "anywhere" => {
                self.split = self.split.filter(|split| *split == Split::Letters).or(Some(Split::Anywhere));
            }
            "text-align" => self.align = alignment(keyword).or(self.align),
            "direction" => self.direction = direction(keyword).or(self.direction),
            "text-indent" => {
                let first = words(keyword).into_iter().find_map(dimension);
                self.indent = first.filter(|indent| *indent != Dimension::Auto).or(self.indent);
            }
            "line-height" => self.line = line_value(keyword).or(self.line),
            "letter-spacing" => self.letters = room(keyword).or(self.letters),
            "word-spacing" => self.words = room(keyword).or(self.words),
            "text-transform" => self.case = case_value(keyword).or(self.case),
            "vertical-align" => self.vertical = vertical(keyword).or(self.vertical),
            "list-style-type" => self.marker = marker(keyword).or(self.marker),
            "list-style-position" => {
                self.inside = match keyword {
                    "inside" => Some(true),
                    "outside" => Some(false),
                    _ => self.inside,
                }
            }
            "list-style" => {
                let words = words(keyword);
                self.inside = Some(words.contains(&"inside"));
                self.marker = Some(words.iter().find_map(|word| marker(word)).unwrap_or(Marker::Disc));
            }
            "content" => self.content = content(value).or(self.content.take()),
            _ => return false,
        }
        true
    }

    /// `text-decoration: underline line-through red`: which lines are drawn, and, where it is said
    /// `whole`, in which colour.
    fn lines_drawn(&mut self, keyword: &str, whole: bool) {
        const STYLES: [&str; 9] = ["solid", "double", "dotted", "dashed", "wavy", "auto", "from-font", "blink", "none"];
        let words = words(keyword);
        let ink = words.iter().find_map(|word| Ink::parse(word));
        let known = |word: &&str| {
            matches!(*word, "underline" | "line-through" | "overline")
                || STYLES.contains(word)
                || dimension(word).is_some()
                || Ink::parse(word).is_some()
        };
        if !words.iter().all(known) {
            return;
        }
        self.underline = Some(words.contains(&"underline"));
        self.strike = Some(words.contains(&"line-through"));
        self.overline = Some(words.contains(&"overline"));
        if whole {
            self.rule = ink;
        }
    }

    /// `font: [style] [weight] size[/line] family`. A bare number before the size is its weight:
    /// a size in the shorthand always has a unit or is a keyword.
    fn font_shorthand(&mut self, value: &str, keyword: &str) {
        let (all, written) = (words(keyword), words(value));
        let is_size = |word: &&str| {
            let size = split_outside(word, '/').next().unwrap_or(word);
            number(size).is_none() && font_size(size).is_some()
        };
        let Some(at) = all.iter().position(is_size) else { return };
        // The line may be apart from its slash: `12px / 16px`.
        let mut size = split_outside(all[at], '/');
        let font_size = size.next().and_then(self::font_size);
        let mut line = size.next().filter(|line| !line.is_empty());
        let mut family_at = at + 1;
        while line.is_none()
            && (all[family_at - 1].ends_with('/') || all.get(family_at).is_some_and(|w| w.starts_with('/')))
        {
            let Some(next) = all.get(family_at) else { break };
            line = Some(next.trim_start_matches('/')).filter(|line| !line.is_empty());
            family_at += 1;
        }
        let Some(family) = FamilyValue::parse(&written.get(family_at..).unwrap_or_default().join(" ")) else { return };
        (self.italic, self.weight, self.small_caps) = (Some(false), Some(WeightValue::Of(400)), Some(false));
        for word in &all[..at] {
            match *word {
                "italic" | "oblique" => self.italic = Some(true),
                "small-caps" => self.small_caps = Some(true),
                word => self.weight = weight(word).or(self.weight),
            }
        }
        self.font_size = font_size;
        self.line = line.and_then(line_value).or(Some(LineValue::Normal));
        self.family = Some(family);
    }
}

fn font_size(keyword: &str) -> Option<FontSize> {
    let reading = |px: f32| Some(FontSize::Reading(px / 16.0));
    match keyword {
        "xx-small" => reading(9.0),
        "x-small" => reading(10.0),
        "small" => reading(13.0),
        "medium" => reading(16.0),
        "large" => reading(18.0),
        "x-large" => reading(24.0),
        "xx-large" => reading(32.0),
        "xxx-large" => reading(48.0),
        "smaller" => Some(FontSize::Times(5.0 / 6.0)),
        "larger" => Some(FontSize::Times(1.2)),
        _ => dimension(keyword).filter(|size| size.is_length() && !size.is_negative()).map(FontSize::Of),
    }
}

fn weight(keyword: &str) -> Option<WeightValue> {
    match keyword {
        "bold" => Some(WeightValue::BOLD),
        "normal" => Some(WeightValue::Of(400)),
        "bolder" => Some(WeightValue::Bolder),
        "lighter" => Some(WeightValue::Lighter),
        _ => number(keyword).filter(|n| (1.0..=1000.0).contains(n)).map(|n| WeightValue::Of(n as u16)),
    }
}

/// Where lines sit, and narrower boxes too by WebKit's own values, as the HTML `align` attribute
/// sets them.
fn alignment(keyword: &str) -> Option<Alignment> {
    let (boxes, keyword) = match keyword.strip_prefix("-webkit-").or_else(|| keyword.strip_prefix("-moz-")) {
        Some(keyword) => (true, keyword),
        None => (false, keyword),
    };
    let side = match keyword {
        "left" => Side::Left,
        "center" => Side::Center,
        "right" => Side::Right,
        "justify" => Side::Both,
        "start" => Side::Start,
        // The side its lines end at, for text that runs left to right.
        "end" => Side::Right,
        _ => return None,
    };
    Some(Alignment { side, boxes })
}

fn direction(keyword: &str) -> Option<Direction> {
    match keyword {
        "ltr" => Some(Direction::LeftToRight),
        "rtl" => Some(Direction::RightToLeft),
        _ => None,
    }
}

fn line_value(keyword: &str) -> Option<LineValue> {
    if keyword == "normal" {
        return Some(LineValue::Normal);
    }
    if let Some(n) = number(keyword) {
        return (n >= 0.0).then_some(LineValue::Times(n));
    }
    dimension(keyword).filter(|line| line.is_length() && !line.is_negative()).map(LineValue::Of)
}

/// Room added between letters or words: none where it is `normal`.
fn room(keyword: &str) -> Option<Dimension> {
    if keyword == "normal" {
        return Some(Dimension::ZERO);
    }
    dimension(keyword).filter(|room| room.is_length())
}

fn white_space(keyword: &str) -> Option<WhiteSpace> {
    match keyword {
        "normal" => Some(WhiteSpace::Normal),
        "nowrap" => Some(WhiteSpace::Unbroken),
        "pre" => Some(WhiteSpace::Kept),
        "pre-wrap" | "break-spaces" => Some(WhiteSpace::KeptWrapping),
        "pre-line" => Some(WhiteSpace::LinesKept),
        _ => None,
    }
}

fn case_value(keyword: &str) -> Option<CaseValue> {
    match keyword {
        "uppercase" => Some(CaseValue::Upper),
        "lowercase" => Some(CaseValue::Lower),
        "capitalize" => Some(CaseValue::Words),
        "none" | "full-width" | "full-size-kana" => Some(CaseValue::AsWritten),
        _ => None,
    }
}

fn vertical(keyword: &str) -> Option<VerticalValue> {
    let at = match keyword {
        "baseline" => VerticalAlign::Baseline,
        "top" => VerticalAlign::Top,
        "middle" => VerticalAlign::Middle,
        "bottom" => VerticalAlign::Bottom,
        "text-top" => VerticalAlign::TextTop,
        "text-bottom" => VerticalAlign::TextBottom,
        "sub" => VerticalAlign::Sub,
        "super" => VerticalAlign::Super,
        _ => {
            return dimension(keyword).filter(|up| up.is_length()).map(VerticalValue::Raised);
        }
    };
    Some(VerticalValue::At(at))
}

fn marker(keyword: &str) -> Option<Marker> {
    Some(match keyword {
        "none" => Marker::Nothing,
        "disc" => Marker::Disc,
        "circle" => Marker::Circle,
        "square" => Marker::Square,
        "decimal" | "decimal-leading-zero" => Marker::Decimal,
        "lower-alpha" | "lower-latin" => Marker::LowerLetter,
        "upper-alpha" | "upper-latin" => Marker::UpperLetter,
        "lower-roman" => Marker::LowerRoman,
        "upper-roman" => Marker::UpperRoman,
        _ => return None,
    })
}

/// The words of a `content` value: its strings, one after another, and nothing for a picture or a
/// counter, which still makes its box. `None` for one that makes none.
fn content(value: &str) -> Option<String> {
    if matches!(value.to_ascii_lowercase().as_str(), "none" | "normal") {
        return None;
    }
    let mut said = String::new();
    // What comes after a slash is said to screen readers alone.
    for word in words(value).into_iter().take_while(|word| *word != "/") {
        match word.to_ascii_lowercase().as_str() {
            "open-quote" => said.push('“'),
            "close-quote" => said.push('”'),
            _ => {
                let quoted = word.strip_prefix(['"', '\'']).and_then(|rest| rest.strip_suffix(['"', '\'']));
                match quoted {
                    Some(quoted) => unescape_into(quoted, &mut said),
                    None if function(word).is_none() => return None,
                    None => {}
                }
            }
        }
    }
    Some(said)
}

/// Adds the CSS string `written`, its escapes (`\2022`, `\"`) the characters they stand for.
fn unescape_into(written: &str, out: &mut String) {
    let mut rest = written.chars().peekable();
    while let Some(c) = rest.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let mut digits = String::new();
        while let Some(digit) = rest.next_if(|c| digits.len() < 6 && c.is_ascii_hexdigit()) {
            digits.push(digit);
        }
        if digits.is_empty() {
            out.extend(rest.next().filter(|c| *c != '\n'));
        } else {
            rest.next_if(char::is_ascii_whitespace);
            out.extend(u32::from_str_radix(&digits, 16).ok().and_then(char::from_u32));
        }
    }
}
