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

use super::{Declaration, closing, outside_strings, split_outside};

/// Deepest nested `var(…)` expansion before giving up (protects against cyclic references).
const MAX_SUBSTITUTION_DEPTH: usize = 8;

/// Maximum expanded length of one declaration value, keeping crafted expansions bounded.
const MAX_EXPANDED_BYTES: usize = 4096;

/// The most text read to expand one declaration value, whatever becomes of it: properties that name
/// each other many times over can take without end to come to nothing.
const MAX_READ_BYTES: usize = 4 * MAX_EXPANDED_BYTES;

/// The most custom properties an element has, its own and those it inherits: many times what a
/// design's own set of them holds. An element that sets one copies the list of them all.
const MAX_VARIABLES: usize = 2048;

/// Inherited CSS custom properties (`--name` -> raw value).
#[derive(Clone, Debug, Default)]
pub(crate) struct Variables {
    values: Rc<HashMap<Rc<str>, Rc<str>>>,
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
                let value = if contains_var(&decl.value) && decl.value.contains(&*decl.property) {
                    match parent.resolve(&decl.value) {
                        Some(expanded) => expanded.into(),
                        None => {
                            map.remove(&decl.property);
                            continue;
                        }
                    }
                } else {
                    decl.value.clone()
                };
                if map.len() < MAX_VARIABLES || map.contains_key(&decl.property) {
                    map.insert(decl.property.clone(), value);
                }
            }
        }
    }

    /// Substitutes every `var(…)` in `value`, returning `None` when a `var(…)` without fallback
    /// names an unset property (making the declaration invalid at computed-value time, per CSS).
    pub fn resolve<'a>(&self, value: &'a str) -> Option<Cow<'a, str>> {
        let mut left = MAX_READ_BYTES;
        self.expand(value, 0, &mut left)
    }

    /// `value` with what each `var(…)` in it names in its place, `depth` of them around it, reading
    /// at most `left` bytes of what they name.
    fn expand<'a>(&self, value: &'a str, depth: usize, left: &mut usize) -> Option<Cow<'a, str>> {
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
            let close = closing(after_open, '(', ')')?;
            let inside = &after_open[..close];
            let substituted = self.substitute_one(inside, depth + 1, left)?;
            if out.len() + substituted.len() > MAX_EXPANDED_BYTES {
                return None;
            }
            out.push_str(&substituted);
            rest = &after_open[close + 1..];
        }
        out.push_str(rest);
        Some(Cow::Owned(out))
    }

    fn substitute_one(&self, inside: &str, depth: usize, left: &mut usize) -> Option<String> {
        let name = split_outside(inside, ',').next().unwrap_or(inside);
        let fallback = inside.get(name.len() + 1..).map(str::trim);
        let name = name.trim();
        if !name.starts_with("--") {
            return None;
        }
        let mut read = |text: &str| {
            *left = left.checked_sub(text.len())?;
            self.expand(text, depth, left).map(Cow::into_owned)
        };
        self.values.get(name).and_then(|stored| read(stored)).or_else(|| read(fallback?))
    }
}

fn contains_var(value: &str) -> bool {
    find_var(value).is_some()
}

/// Where the first `var(` outside strings is, in whatever case.
fn find_var(value: &str) -> Option<usize> {
    let bytes = value.as_bytes();
    outside_strings(value).map(|(at, _)| at).find(|&at| {
        let named = bytes[at..].get(..4).is_some_and(|name| name.eq_ignore_ascii_case(b"var("));
        named && !bytes[..at].last().is_some_and(|before| before.is_ascii_alphanumeric() || *before == b'-')
    })
}

#[cfg(test)]
mod tests;
