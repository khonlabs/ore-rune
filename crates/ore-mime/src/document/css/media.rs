//! Media queries (`@media screen and (prefers-color-scheme: dark)`): in which colour schemes the
//! rules inside one apply.
//!
//! A page is read once for every width the reader can take, on a screen, in a colour scheme. A
//! query holds where everything it asks is known then: the medium (`all`, `screen`) and the colour
//! scheme the page is read in (`prefers-color-scheme`). Anything else it asks (width, height,
//! orientation, resolution, pointer…) is unknown, as Media Queries Level 4 has a feature it doesn't
//! know be, and so is a query that can't be read; a query that comes to unknown doesn't hold. Such
//! rules lay a page out for a phone or for one mail program, not for the page as read here.
//!
//! Reading is linear in the query's length: brackets are looked into at most [`MAX_DEPTH`] deep.

use ore_core::document::ColorScheme;

use super::split_outside;

/// The deepest brackets in a query are looked into; deeper ones are unknown.
const MAX_DEPTH: usize = 8;

/// In which colour schemes a media query list holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Media {
    light: bool,
    dark: bool,
}

impl Media {
    /// Outside every `@media`: in either scheme.
    pub const ALL: Self = Self { light: true, dark: true };

    /// The media query list `list`: an `@media` rule's prelude.
    pub fn of(list: &str) -> Self {
        let list = list.to_ascii_lowercase();
        Self { light: holds(&list, ColorScheme::Light), dark: holds(&list, ColorScheme::Dark) }
    }

    /// An `@media` of `self` inside one of `outer`: where both hold.
    pub fn within(self, outer: Self) -> Self {
        Self { light: self.light && outer.light, dark: self.dark && outer.dark }
    }

    pub fn holds(self, scheme: ColorScheme) -> bool {
        match scheme {
            ColorScheme::Light => self.light,
            ColorScheme::Dark => self.dark,
        }
    }

    /// Whether it holds in no scheme: the rules inside never apply.
    pub fn never(self) -> bool {
        !self.light && !self.dark
    }
}

/// Whether the query list `list` (in lowercase) holds for a page read in `scheme`: one of its
/// queries does. An empty list holds, as no query narrows it.
fn holds(list: &str, scheme: ColorScheme) -> bool {
    list.trim().is_empty() || split_outside(list, ',').any(|query| self::query(query, scheme) == Truth::True)
}

/// What a media query comes to: true, false, or unknown where it asks what isn't known or can't be
/// read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Truth {
    True,
    False,
    Unknown,
}

impl Truth {
    fn of(value: bool) -> Self {
        if value { Self::True } else { Self::False }
    }

    fn not(self) -> Self {
        match self {
            Self::True => Self::False,
            Self::False => Self::True,
            Self::Unknown => Self::Unknown,
        }
    }

    fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::False, _) | (_, Self::False) => Self::False,
            (Self::True, Self::True) => Self::True,
            _ => Self::Unknown,
        }
    }

    fn or(self, other: Self) -> Self {
        match (self, other) {
            (Self::True, _) | (_, Self::True) => Self::True,
            (Self::False, Self::False) => Self::False,
            _ => Self::Unknown,
        }
    }
}

/// A word of a query, or what a pair of brackets holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Piece<'a> {
    Word(&'a str),
    Group(&'a str),
}

/// One query: `[not | only] <medium> [and <condition>]`, or a condition alone.
fn query(text: &str, scheme: ColorScheme) -> Truth {
    let Some(pieces) = pieces(text) else { return Truth::Unknown };
    match pieces.as_slice() {
        [Piece::Word(modifier @ ("not" | "only")), Piece::Word(medium), rest @ ..] => {
            let truth = self::medium(medium).and(after_medium(rest, scheme));
            if *modifier == "not" { truth.not() } else { truth }
        }
        [Piece::Word(medium), rest @ ..] if *medium != "not" => self::medium(medium).and(after_medium(rest, scheme)),
        _ => condition(&pieces, true, scheme, 0),
    }
}

/// Whether the reader is the medium `name`: a screen, which `all` takes in too.
fn medium(name: &str) -> Truth {
    match name {
        "all" | "screen" => Truth::True,
        // Words that can't name one: the query is not one.
        "not" | "only" | "and" | "or" | "layer" => Truth::Unknown,
        _ => Truth::False,
    }
}

/// What follows the medium: nothing, or `and` and a condition without `or`.
fn after_medium(pieces: &[Piece], scheme: ColorScheme) -> Truth {
    match pieces {
        [] => Truth::True,
        [Piece::Word("and"), rest @ ..] => condition(rest, false, scheme, 0),
        _ => Truth::Unknown,
    }
}

/// `not (…)`, or bracketed tests joined all by `and` or, where `or` is allowed, all by `or`.
fn condition(pieces: &[Piece], or: bool, scheme: ColorScheme, depth: usize) -> Truth {
    let (first, rest) = match pieces {
        [Piece::Word("not"), Piece::Group(inner)] => return in_brackets(inner, scheme, depth).not(),
        [Piece::Group(first), rest @ ..] => (in_brackets(first, scheme, depth), rest),
        _ => return Truth::Unknown,
    };
    let joiner = match rest.first() {
        None => return first,
        Some(Piece::Word(joiner @ "and")) => *joiner,
        Some(Piece::Word(joiner @ "or")) if or => *joiner,
        Some(_) => return Truth::Unknown,
    };
    let mut truth = first;
    for pair in rest.chunks(2) {
        // Joiners mixed, or one without its test: the condition can't be read.
        let [Piece::Word(word), Piece::Group(inner)] = pair else { return Truth::Unknown };
        if *word != joiner {
            return Truth::Unknown;
        }
        let next = in_brackets(inner, scheme, depth);
        truth = if joiner == "and" { truth.and(next) } else { truth.or(next) };
    }
    truth
}

/// What a pair of brackets holds: a condition of its own, or a media feature.
fn in_brackets(inner: &str, scheme: ColorScheme, depth: usize) -> Truth {
    if depth >= MAX_DEPTH {
        return Truth::Unknown;
    }
    match pieces(inner) {
        Some(pieces) if matches!(pieces.first(), Some(Piece::Group(_) | Piece::Word("not"))) => {
            condition(&pieces, true, scheme, depth + 1)
        }
        Some(_) => feature(inner, scheme),
        None => Truth::Unknown,
    }
}

/// A media feature: `prefers-color-scheme: dark`, or its name alone, which holds whatever the
/// scheme. Every other feature, and every range, is unknown.
fn feature(text: &str, scheme: ColorScheme) -> Truth {
    match text.split_once(':') {
        Some((name, value)) if name.trim() == "prefers-color-scheme" => match value.trim() {
            "light" => Truth::of(scheme == ColorScheme::Light),
            "dark" => Truth::of(scheme == ColorScheme::Dark),
            _ => Truth::Unknown,
        },
        None if text.trim() == "prefers-color-scheme" => Truth::True,
        _ => Truth::Unknown,
    }
}

/// `text`'s words and bracketed groups, in order; `None` when its brackets don't pair.
fn pieces(text: &str) -> Option<Vec<Piece<'_>>> {
    let mut pieces = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        if let Some(inner) = rest.strip_prefix('(') {
            let close = closing(inner)?;
            pieces.push(Piece::Group(&inner[..close]));
            rest = &inner[close + 1..];
        } else {
            let end = rest.find(|c: char| c.is_whitespace() || c == '(' || c == ')').unwrap_or(rest.len());
            if end == 0 {
                return None;
            }
            pieces.push(Piece::Word(&rest[..end]));
            rest = &rest[end..];
        }
        rest = rest.trim_start();
    }
    Some(pieces)
}

/// Where the bracket opened just before `text` closes, as an index into `text`.
fn closing(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (index, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(index),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests;
