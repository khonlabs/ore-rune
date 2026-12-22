//! A page's style sheets (`<style>`): its rules, and which of them an element matches.
//!
//! Selectors are parsed by [`super::selectors`]; rules inside `@media` apply in the colour schemes
//! their queries hold in ([`Media`]), and other at-rules are skipped whole.
//!
//! Reading is linear in the sheet's length. Rules are filed by what the element itself must be
//! (its id, a class, its name), so an element is tried only against rules that can match it; a
//! selector looks at most [`MAX_ANCESTORS`] elements up; and matching a whole page does at most
//! [`MATCHING_BUDGET`] tests, after which its sheets stop applying, so no page can make reading it
//! slow.

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use ore_core::document::ColorScheme;

use super::media::Media;
use super::selectors::{Ancestor, Selector};
use super::{Declaration, split_outside};

/// The most ancestors a selector looks among: deeper than any page's own nesting of boxes.
pub(crate) const MAX_ANCESTORS: usize = 128;

/// The most preceding element siblings kept per open parent when a sheet uses `+` or `~`.
pub(crate) const MAX_SIBLINGS: usize = 64;

/// The most compound tests matching one page's elements does: many times what a long newsletter
/// with a large sheet needs.
pub(crate) const MATCHING_BUDGET: usize = 4_000_000;

/// The most rules kept from a page's sheets: far more than any message needs, and a bound on the
/// work of matching every element against them.
const MAX_RULES: usize = 4096;

/// The deepest `@media` rules nest whose rules are read: more than any page needs.
pub(crate) const MAX_MEDIA_NESTING: usize = 4;

/// An element as selectors see it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Element {
    /// In lowercase.
    pub name: String,
    pub id: Option<String>,
    pub classes: Vec<String>,
    /// Attribute `(name, value)` pairs, names in lowercase.
    pub attributes: Vec<(String, String)>,
    /// A link: an `a` with an `href`.
    pub link: bool,
    /// The page's root element, `<html>`.
    pub root: bool,
    /// Holds neither element children nor text.
    pub empty: bool,
    /// 1-based position among its parent's element children (0 when detached).
    pub child_index: u32,
    pub child_count: u32,
    /// 1-based position among its parent's element children with the same tag name.
    pub type_index: u32,
    pub type_count: u32,
}

impl Element {
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }
}

/// The rules of a page's style sheets, in order, filed by what the element they style must be.
#[derive(Debug, Default)]
pub(crate) struct Sheet {
    rules: Vec<Rule>,
    /// Places in `rules`, by the id, class or name a rule's last compound asks for, in that order
    /// of preference, or among those that ask for none.
    by_id: HashMap<String, Vec<usize>>,
    by_class: HashMap<String, Vec<usize>>,
    by_name: HashMap<String, Vec<usize>>,
    any: Vec<usize>,
    uses_siblings: bool,
}

/// What matching a page's elements has left to spend, of [`MATCHING_BUDGET`].
#[derive(Debug)]
pub(crate) struct Budget(usize);

impl Default for Budget {
    fn default() -> Self {
        Self(MATCHING_BUDGET)
    }
}

impl Budget {
    /// Spends one test; false once there is none left.
    pub fn spend(&mut self) -> bool {
        self.0 = self.0.saturating_sub(1);
        self.0 > 0
    }
}

#[derive(Debug)]
struct Rule {
    selector: Selector,
    /// Where it comes in the sheets: a later rule of the same specificity wins.
    order: usize,
    /// The colour schemes it applies in: where the `@media` rules it is in hold.
    media: Media,
    declarations: Rc<[Declaration]>,
}

impl Sheet {
    /// Adds the rules of one `<style>` element's `text`, which applies where `media` holds.
    pub fn add(&mut self, media: Media, text: &str) {
        if !media.never() {
            self.add_rules(&without_comments(text), media, 0);
        }
    }

    pub fn uses_siblings(&self) -> bool {
        self.uses_siblings
    }

    /// Adds the rules of `text`, which apply where `media` holds, inside `nesting` `@media` rules.
    fn add_rules(&mut self, text: &str, media: Media, nesting: usize) {
        let mut rest = text;
        while self.rules.len() < MAX_RULES {
            rest = rest.trim_start();
            if rest.is_empty() {
                break;
            }
            if rest.starts_with('@') {
                rest = self.at_rule(rest, media, nesting);
                continue;
            }
            let Some(open) = rest.find('{') else { break };
            let prelude = &rest[..open];
            let Some(close) = block_end(&rest[open..]) else { break };
            let block = &rest[open + 1..open + close];
            rest = &rest[open + close + 1..];
            let declarations: Rc<[Declaration]> = super::declarations(block).collect();
            if declarations.is_empty() {
                continue;
            }
            for selector in split_outside(prelude, ',').filter_map(Selector::parse) {
                if self.rules.len() >= MAX_RULES {
                    break;
                }
                self.uses_siblings |= selector.uses_siblings();
                self.file(Rule { selector, order: self.rules.len(), media, declarations: declarations.clone() });
            }
        }
    }

    /// Reads the at-rule `text` starts with, among rules that apply where `media` holds: an
    /// `@media`'s rules apply where its queries hold as well; any other is skipped. What follows it.
    fn at_rule<'t>(&mut self, text: &'t str, media: Media, nesting: usize) -> &'t str {
        let name_end = text[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).map_or(text.len(), |n| n + 1);
        if !text[1..name_end].eq_ignore_ascii_case("media") {
            return skip_at_rule(text);
        }
        let after = &text[name_end..];
        let Some(open) = after.find(['{', ';']).filter(|&open| after[open..].starts_with('{')) else {
            return skip_at_rule(text);
        };
        let Some(close) = block_end(&after[open..]) else { return "" };
        let inner = Media::of(&after[..open]).within(media);
        if nesting < MAX_MEDIA_NESTING && !inner.never() {
            self.add_rules(&after[open + 1..open + close], inner, nesting + 1);
        }
        &after[open + close + 1..]
    }

    /// Adds `rule`, filed by what its last compound asks the element to be.
    fn file(&mut self, rule: Rule) {
        let place = self.rules.len();
        let Some((subject, _)) = rule.selector.compounds.last() else { return };
        let shelf = match (&subject.id, subject.classes.first(), &subject.name) {
            (Some(id), _, _) => self.by_id.entry(id.clone()).or_default(),
            (None, Some(class), _) => self.by_class.entry(class.clone()).or_default(),
            (None, None, Some(name)) => self.by_name.entry(name.clone()).or_default(),
            (None, None, None) => &mut self.any,
        };
        shelf.push(place);
        self.rules.push(rule);
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// The declarations of every rule that applies in `scheme` and `element` matches, `siblings`
    /// being its preceding closed siblings in its parent and `ancestors` holding it nearest last
    /// (the nearest [`MAX_ANCESTORS`] are looked among), in cascade order: by specificity, then by
    /// rule order. `None` once `budget` runs out.
    pub fn matching_with_siblings(
        &self,
        element: &Element,
        siblings: &VecDeque<Rc<Element>>,
        ancestors: &[Ancestor<'_>],
        scheme: ColorScheme,
        budget: &mut Budget,
    ) -> Option<Vec<&[Declaration]>> {
        let ancestors = &ancestors[ancestors.len().saturating_sub(MAX_ANCESTORS)..];
        let mut candidates: Vec<usize> = Vec::new();
        let shelves = element.id.iter().filter_map(|id| self.by_id.get(id));
        let shelves = shelves.chain(element.classes.iter().filter_map(|class| self.by_class.get(class)));
        for shelf in shelves.chain(self.by_name.get(&element.name)).chain([&self.any]) {
            candidates.extend(shelf);
        }
        candidates.sort_unstable();
        candidates.dedup();
        let mut matched: Vec<&Rule> = Vec::new();
        let applying = candidates.into_iter().map(|place| &self.rules[place]).filter(|rule| rule.media.holds(scheme));
        for rule in applying {
            if rule.selector.matches(element, siblings, ancestors, budget)? {
                matched.push(rule);
            }
        }
        matched.sort_by_key(|rule| (rule.selector.specificity, rule.order));
        Some(matched.into_iter().map(|rule| &*rule.declarations).collect())
    }

    /// Matches `element` inside `ancestors` when no preceding siblings are present (such as the
    /// root element or unit tests without sibling lists).
    pub fn matching(
        &self,
        element: &Element,
        ancestors: &[&Element],
        scheme: ColorScheme,
        budget: &mut Budget,
    ) -> Option<Vec<&[Declaration]>> {
        let empty = VecDeque::new();
        let wrapped: Vec<Ancestor<'_>> =
            ancestors.iter().map(|ancestor| Ancestor { element: ancestor, closed_children: &empty }).collect();
        self.matching_with_siblings(element, &empty, &wrapped, scheme, budget)
    }
}

/// `text` without its `/* … */` comments; an unclosed one runs to the end.
pub(crate) fn without_comments(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        kept.push_str(&rest[..start]);
        kept.push(' ');
        match rest[start + 2..].find("*/") {
            Some(end) => rest = &rest[start + 2 + end + 2..],
            None => return kept,
        }
    }
    kept.push_str(rest);
    // `<!--` and `-->` around a sheet hid it from browsers older than style sheets.
    kept.replace("<!--", " ").replace("-->", " ")
}

/// Where the block opened by the `{` that `text` starts with closes, as an index into `text`;
/// `None` when it never does.
pub(crate) fn block_end(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote = None;
    for (index, c) in text.char_indices() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '{') => depth += 1,
            (None, '}') => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// What follows the at-rule `text` starts with: past its block, or past its `;` when it has none.
pub(crate) fn skip_at_rule(text: &str) -> &str {
    let semicolon = text.find(';');
    match text.find('{') {
        Some(open) if semicolon.is_none_or(|semicolon| open < semicolon) => {
            block_end(&text[open..]).map_or("", |close| &text[open + close + 1..])
        }
        _ => semicolon.map_or("", |semicolon| &text[semicolon + 1..]),
    }
}

#[cfg(test)]
mod tests;
