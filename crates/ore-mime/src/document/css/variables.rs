//! CSS custom properties (`--brand: #1a73e8`) and `var(--brand, #000)` substitution.
//!
//! Custom properties cascade and inherit down the element tree like text styles. Most elements
//! never declare one, so an element shares its parent's map through `Rc` until it sets a `--*`
//! property of its own. Values are stored raw and expanded when read (per CSS Custom Properties
//! Level 1), so `:root { --btn: var(--brand); --brand: #2da44e }` works in either order and child
//! overrides propagate naturally; [`MAX_SUBSTITUTION_DEPTH`] breaks cyclic references cleanly.

use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

use super::Declaration;

/// Deepest nested `var(…)` expansion before giving up (protects against cyclic references).
const MAX_SUBSTITUTION_DEPTH: usize = 8;

/// Maximum expanded length of one declaration value, keeping crafted expansions bounded.
const MAX_EXPANDED_BYTES: usize = 4096;

/// Inherited CSS custom properties (`--name` -> raw value).
#[derive(Clone, Debug, Default)]
pub(crate) struct Variables {
    values: Rc<HashMap<String, String>>,
}

impl Variables {
    /// Applies any `--*` custom properties from `matched` rules and `inline` style in cascade
    /// order (normal declarations first, `!important` last).
    pub fn extend(&mut self, matched: &[&[Declaration]], inline: &[Declaration]) {
        let has_custom = matched
            .iter()
            .flat_map(|decls| decls.iter())
            .chain(inline.iter())
            .any(|decl| decl.property.starts_with("--"));
        if !has_custom {
            return;
        }
        let parent = self.clone();
        let map = Rc::make_mut(&mut self.values);
        for important in [false, true] {
            let iter = matched
                .iter()
                .flat_map(|decls| decls.iter())
                .chain(inline.iter())
                .filter(|decl| decl.important == important && decl.property.starts_with("--"));
            for decl in iter {
                // If `--x` references `var(--x)` itself, resolve that against the parent value
                // before overwriting `--x` so it does not turn into a self-cycle.
                let value = if contains_var(&decl.value) && decl.value.contains(&decl.property) {
                    match parent.expand(&decl.value, 0) {
                        Some(expanded) => expanded.into_owned(),
                        None => {
                            map.remove(&decl.property);
                            continue;
                        }
                    }
                } else {
                    decl.value.clone()
                };
                map.insert(decl.property.clone(), value);
            }
        }
    }

    /// Substitutes every `var(…)` in `value`, returning `None` when a `var(…)` without fallback
    /// names an unset property (making the declaration invalid at computed-value time, per CSS).
    pub fn resolve<'a>(&self, value: &'a str) -> Option<Cow<'a, str>> {
        if !contains_var(value) {
            return Some(Cow::Borrowed(value));
        }
        self.expand(value, 0)
    }

    fn expand<'a>(&self, value: &'a str, depth: usize) -> Option<Cow<'a, str>> {
        if !contains_var(value) {
            return Some(Cow::Borrowed(value));
        }
        if depth >= MAX_SUBSTITUTION_DEPTH {
            return None;
        }
        let mut out = String::with_capacity(value.len());
        let mut rest = value;
        while let Some(at) = find_var(rest) {
            out.push_str(&rest[..at]);
            let after_open = &rest[at + 4..];
            let close = closing_paren(after_open)?;
            let inside = &after_open[..close];
            let substituted = self.substitute_one(inside, depth + 1)?;
            if out.len() + substituted.len() > MAX_EXPANDED_BYTES {
                return None;
            }
            out.push_str(&substituted);
            rest = &after_open[close + 1..];
        }
        out.push_str(rest);
        Some(Cow::Owned(out))
    }

    fn substitute_one(&self, inside: &str, depth: usize) -> Option<String> {
        let (name, fallback) = match first_top_level_comma(inside) {
            Some(comma) => (inside[..comma].trim(), Some(inside[comma + 1..].trim())),
            None => (inside.trim(), None),
        };
        if !name.starts_with("--") {
            return None;
        }
        if let Some(stored) = self.values.get(name)
            && let Some(expanded) = self.expand(stored, depth)
        {
            return Some(expanded.into_owned());
        }
        match fallback {
            Some(fallback) => self.expand(fallback, depth).map(Cow::into_owned),
            None => None,
        }
    }
}

/// Fast ASCII case-insensitive check for `var(`.
fn contains_var(value: &str) -> bool {
    find_var(value).is_some()
}

/// Byte index of the first `,` outside nested brackets and quotes.
fn first_top_level_comma(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    for (index, c) in text.char_indices() {
        match (quote, c) {
            (Some(open), ch) if ch == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            (None, ',') if depth == 0 => return Some(index),
            _ => {}
        }
    }
    None
}

/// Byte index of the next ASCII case-insensitive `var(` outside quotes.
fn find_var(value: &str) -> Option<usize> {
    let bytes = value.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        match (quote, b) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(b),
            (None, _) if i + 4 <= bytes.len() && bytes[i..i + 4].eq_ignore_ascii_case(b"var(") => {
                let boundary_before = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'-');
                if boundary_before {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1
    }
    None
}

/// Index of the `)` closing the `(` right before `text`, ignoring brackets inside quotes.
fn closing_paren(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    for (index, c) in text.char_indices() {
        match (quote, c) {
            (Some(open), ch) if ch == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') if depth == 0 => return Some(index),
            (None, ')') => depth -= 1,
            _ => {}
        }
    }
    None
}
