//! The colour schemes a page says it reads in (CSS Color Adjustment Level 1 `color-scheme`, on its
//! root element or in its `<meta name="color-scheme">`), and the one a window reads it in.
//!
//! A page that names a scheme chose its colours for it, and gives its own styles for each it names
//! (`@media (prefers-color-scheme: dark)`); one that names none (`normal`) was written for the light
//! page mail is read on. `only` forbids a reader from recolouring the page, which Ore never does,
//! and a name Ore doesn't know means nothing.

use ore_core::document::ColorScheme;

/// The colour schemes a page says it reads in: none where it says `normal`, or nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ColorSchemes {
    light: bool,
    dark: bool,
}

impl ColorSchemes {
    /// What a page says by saying nothing.
    pub const NORMAL: Self = Self { light: false, dark: false };

    /// The value `normal | [ light | dark | <custom-ident> ]+ && only?`; `None` when it isn't one.
    pub fn parse(value: &str) -> Option<Self> {
        let lower = value.to_ascii_lowercase();
        let words: Vec<&str> = lower.split_whitespace().collect();
        if let ["normal" | "inherit" | "initial" | "unset" | "revert" | "revert-layer"] = words.as_slice() {
            // Each but `normal` means the scheme of the element around, and the root has none.
            return Some(Self::NORMAL);
        }
        // `only` once, first or last, and a name or more besides.
        let names = match words.as_slice() {
            ["only", names @ ..] | [names @ .., "only"] => names,
            names => names,
        };
        if names.is_empty() || !names.iter().all(|name| is_name(name)) {
            return None;
        }
        Some(Self { light: names.contains(&"light"), dark: names.contains(&"dark") })
    }

    /// Whether it names no scheme Ore reads in.
    pub fn is_normal(self) -> bool {
        self == Self::NORMAL
    }

    /// The scheme a window in `window` reads the page in: the window's own where the page reads
    /// in it, else the one the page names; `None` where it names none.
    pub fn used(self, window: ColorScheme) -> Option<ColorScheme> {
        match (self.light, self.dark) {
            (true, true) => Some(window),
            (true, false) => Some(ColorScheme::Light),
            (false, true) => Some(ColorScheme::Dark),
            (false, false) => None,
        }
    }
}

/// Whether `word` could name a colour scheme: an identifier other than a keyword `color-scheme`
/// keeps for itself.
fn is_name(word: &str) -> bool {
    let mut chars = word.chars();
    let starts = chars.next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '-');
    starts
        && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '-')
        && !matches!(word, "normal" | "only" | "inherit" | "initial" | "unset" | "revert" | "revert-layer" | "default")
}

#[cfg(test)]
mod tests;
