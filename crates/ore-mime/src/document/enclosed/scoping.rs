//! A page's rules kept to the page once it is set inside another: each selector reaches only what the
//! element the page is in holds ([`scoped`]), so a sheet that styles every link or paragraph
//! leaves the words around the page as they are.

use super::super::css::{outside_strings, split_at};

/// `selectors`, a rule's list of them, each reaching only into the element of class `scope`, which
/// stands for the page's `<html>`, and the `<div>` in it for its `<body>`. Empty when none of them
/// can be told so.
pub(super) fn scoped(selectors: &str, scope: &str) -> String {
    let scoped: Vec<String> = list(selectors).filter_map(|selector| one(selector.trim(), scope)).collect();
    scoped.join(", ")
}

/// `selector` reaching only into the element of class `scope`: `None` for one that says nothing, asks
/// for more of the page's `<html>` than its place in another page can answer, or for what is beside
/// it, where a page has nothing and another has its own words.
fn one(selector: &str, scope: &str) -> Option<String> {
    if selector.is_empty() {
        return None;
    }
    let inside = match root(selector, &["html", ":root"]) {
        Some("") => return Some(format!(".{scope}")),
        Some(after) if after.starts_with(is_combinator) => after.trim_start().trim_start_matches('>').trim_start(),
        Some(_) => return None,
        None => selector,
    };
    if inside.starts_with(['+', '~']) {
        return None;
    }
    match root(inside, &["body"]) {
        Some(after) => Some(format!(".{scope} > div{after}")),
        None => Some(format!(".{scope} {inside}")),
    }
}

/// What follows the element `selector` starts with, when it is one of `names`.
fn root<'s>(selector: &'s str, names: &[&str]) -> Option<&'s str> {
    names.iter().find_map(|name| {
        let (start, after) = selector.split_at_checked(name.len())?;
        let goes_on =
            after.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '\\') || !c.is_ascii());
        (start.eq_ignore_ascii_case(name) && !goes_on).then_some(after)
    })
}

/// Whether `c` parts what a selector asks of one element from what it asks of another.
fn is_combinator(c: char) -> bool {
    c.is_whitespace() || matches!(c, '>' | '+' | '~')
}

/// The selectors of the list `selectors`: a comma in brackets or a string parts none.
fn list(selectors: &str) -> impl Iterator<Item = &str> {
    let mut depth = 0_usize;
    let commas = outside_strings(selectors).filter(move |&(_, c)| {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && c == ','
    });
    split_at(selectors, commas)
}

#[cfg(test)]
mod tests;
