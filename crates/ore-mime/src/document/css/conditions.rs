//! The conditions of `@media` and `@supports` rules: features in brackets, joined by `and`, `or` and
//! `not`, read once and asked as often as the page is read.
//!
//! What a condition asks that isn't known, or can't be read, is neither true nor false, as Media
//! Queries Level 4 has a feature it doesn't know be; a condition that comes to neither doesn't hold.
//! Reading is linear in the condition's length: brackets are looked into at most [`MAX_DEPTH`] deep.

/// The deepest brackets in a condition are looked into; deeper ones are unknown.
pub(super) const MAX_DEPTH: usize = 8;

/// What a condition comes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Truth {
    True,
    False,
    Unknown,
}

impl Truth {
    pub fn of(value: bool) -> Self {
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
        self.not().and(other.not()).not()
    }
}

/// A condition on features of kind `F`.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Condition<F> {
    Is(Truth),
    Feature(F),
    Not(Box<Condition<F>>),
    All(Vec<Condition<F>>),
    Any(Vec<Condition<F>>),
}

impl<F> Condition<F> {
    /// What it comes to where `holds` says whether a feature does.
    pub fn truth(&self, holds: &impl Fn(&F) -> bool) -> Truth {
        match self {
            Self::Is(truth) => *truth,
            Self::Feature(feature) => Truth::of(holds(feature)),
            Self::Not(inner) => inner.truth(holds).not(),
            Self::All(each) => each.iter().fold(Truth::True, |all, one| all.and(one.truth(holds))),
            Self::Any(each) => each.iter().fold(Truth::False, |any, one| any.or(one.truth(holds))),
        }
    }

    /// Calls `f` with each feature it asks for.
    pub fn each_feature(&self, f: &mut impl FnMut(&F)) {
        match self {
            Self::Is(_) => {}
            Self::Feature(feature) => f(feature),
            Self::Not(inner) => inner.each_feature(f),
            Self::All(each) | Self::Any(each) => each.iter().for_each(|one| one.each_feature(f)),
        }
    }
}

/// A word of a condition, or what a pair of brackets holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Piece<'a> {
    Word(&'a str),
    Group(&'a str),
}

/// `not (…)`, or bracketed tests joined all by `and` or, where `or` is allowed, all by `or`, each
/// feature read by `feature`: what isn't one is unknown.
pub(super) fn condition<F>(
    pieces: &[Piece],
    or: bool,
    feature: &impl Fn(&str) -> Condition<F>,
    depth: usize,
) -> Condition<F> {
    const UNKNOWN: Truth = Truth::Unknown;
    let (first, rest) = match pieces {
        [Piece::Word("not"), Piece::Group(inner)] => {
            return Condition::Not(Box::new(in_brackets(inner, feature, depth)));
        }
        [Piece::Group(first), rest @ ..] => (in_brackets(first, feature, depth), rest),
        _ => return Condition::Is(UNKNOWN),
    };
    let joiner = match rest.first() {
        None => return first,
        Some(Piece::Word(joiner @ "and")) => *joiner,
        Some(Piece::Word(joiner @ "or")) if or => *joiner,
        Some(_) => return Condition::Is(UNKNOWN),
    };
    let mut each = vec![first];
    for pair in rest.chunks(2) {
        // Joiners mixed, or one without its test: the condition can't be read.
        match pair {
            [Piece::Word(word), Piece::Group(inner)] if *word == joiner => {
                each.push(in_brackets(inner, feature, depth));
            }
            _ => return Condition::Is(UNKNOWN),
        }
    }
    if joiner == "and" { Condition::All(each) } else { Condition::Any(each) }
}

/// What a pair of brackets holds: a condition of its own, or a feature.
fn in_brackets<F>(inner: &str, feature: &impl Fn(&str) -> Condition<F>, depth: usize) -> Condition<F> {
    if depth >= MAX_DEPTH {
        return Condition::Is(Truth::Unknown);
    }
    match pieces(inner) {
        Some(pieces) if matches!(pieces.first(), Some(Piece::Group(_) | Piece::Word("not"))) => {
            condition(&pieces, true, feature, depth + 1)
        }
        Some(_) => feature(inner),
        None => Condition::Is(Truth::Unknown),
    }
}

/// `text`'s words and bracketed groups, in order; `None` when its brackets don't pair.
pub(super) fn pieces(text: &str) -> Option<Vec<Piece<'_>>> {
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
