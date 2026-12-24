//! A page's style sheets (`<style>`): its rules, and which of them an element matches.
//!
//! Selectors are parsed by [`super::selectors`]; rules inside `@media` apply in the windows their
//! queries hold in ([`Media`]), those inside `@supports` where Ore reads what it asks for, and those
//! inside `@layer` wherever they are; other at-rules are skipped whole. A page's sheets are read
//! once, and each window it is read for looks through a [`View`] of them.
//!
//! Reading is linear in the sheet's length. Rules are filed by what the element itself must be
//! (its id, a class, its name), so an element is tried only against rules that can match it, and
//! of those only against the ones the elements around it are called right for ([`Called`]); a
//! selector looks at most [`MAX_ANCESTORS`] elements up; and matching a whole page does at most
//! [`MATCHING_BUDGET`] tests, and gives its elements at most [`STYLING_BUDGET`] of declarations,
//! after which its sheets stop applying, so no page can make reading it slow.

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use ore_core::document::{Px, Window};

use super::conditions::{self, Condition, Truth};
use super::media::Media;
use super::selectors::{Ancestor, Called, Generated, Selector};
use super::{Declaration, Declared, closing, split_outside};

/// The most ancestors a selector looks among: deeper than any page's own nesting of boxes.
pub(crate) const MAX_ANCESTORS: usize = 128;

/// The most preceding element siblings kept per open parent when a sheet uses `+` or `~`.
pub(crate) const MAX_SIBLINGS: usize = 64;

/// The most compound tests matching one page's elements does: many times what a long newsletter
/// with a large sheet needs.
pub(crate) const MATCHING_BUDGET: usize = 4_000_000;

/// The most bytes of declarations one page's elements are given, a rule's again for each element that
/// matches it: many times what a long newsletter needs whose every element a rule resets.
const STYLING_BUDGET: usize = 128 << 20;

/// The most rules kept from a page's sheets: far more than any message needs, and a bound on the
/// work of matching every element against them.
const MAX_RULES: usize = 4096;

/// The deepest at-rules nest whose rules are read: more than any page needs.
pub(crate) const MAX_MEDIA_NESTING: usize = 4;

/// An element as selectors see it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Element<'t> {
    /// In lowercase.
    pub name: &'t str,
    pub id: Option<&'t str>,
    pub classes: Vec<&'t str>,
    /// These three at a glance ([`Element::named`]).
    pub called: Called,
    /// Attribute `(name, value)` pairs, names in lowercase.
    pub attributes: &'t [(String, String)],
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

impl<'t> Element<'t> {
    /// An element `name` of `id` and `classes`, with nothing else known of it.
    pub fn named(name: &'t str, id: Option<&'t str>, classes: Vec<&'t str>) -> Self {
        Self { called: Called::of(Some(name), id, classes.iter().copied()), name, id, classes, ..Self::default() }
    }

    pub fn attribute(&self, name: &str) -> Option<&'t str> {
        self.attributes.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }
}

/// The rules of a page's style sheets, in order, filed by what the element they style must be.
#[derive(Debug, Default)]
pub(crate) struct Sheet {
    rules: Vec<Rule>,
    /// Where rules apply, each once: a rule names its own by its place.
    media: Vec<Media>,
    /// Places in `rules`, by the id, class or name a rule's last compound asks for, in that order
    /// of preference, or among those that ask for none.
    by_id: HashMap<String, Vec<usize>>,
    by_class: HashMap<String, Vec<usize>>,
    by_name: HashMap<String, Vec<usize>>,
    any: Vec<usize>,
    uses_siblings: bool,
}

/// What matching a page's elements has left to spend.
#[derive(Debug)]
pub(crate) struct Budget {
    /// Of [`MATCHING_BUDGET`].
    tests: usize,
    /// Of [`STYLING_BUDGET`].
    bytes: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self { tests: MATCHING_BUDGET, bytes: STYLING_BUDGET }
    }
}

impl Budget {
    /// Spends one test; false once there is none left.
    pub fn spend(&mut self) -> bool {
        self.tests = self.tests.saturating_sub(1);
        self.tests > 0
    }

    /// Spends the `bytes` of a rule's declarations; false once there are none left.
    fn give(&mut self, bytes: usize) -> bool {
        self.bytes = self.bytes.saturating_sub(bytes);
        self.bytes > 0
    }
}

#[derive(Debug)]
struct Rule {
    selector: Selector,
    /// The place in the sheet's list of where it applies: where the `@media` rules it is in hold.
    media: usize,
    declarations: Rc<[Declaration]>,
    /// How many bytes its declarations are.
    bytes: usize,
}

impl Sheet {
    /// Adds the rules of one `<style>` element's `text`, which applies where `media` holds.
    pub fn add(&mut self, media: Media, text: &str) {
        self.add_group(&without_comments(text), media, 0);
    }

    pub fn uses_siblings(&self) -> bool {
        self.uses_siblings
    }

    /// Adds the rules of `text`, all of which apply where `media` holds, inside `nesting` at-rules.
    fn add_group(&mut self, text: &str, media: Media, nesting: usize) {
        if nesting > MAX_MEDIA_NESTING || media.never() {
            return;
        }
        let mut place = None;
        let mut rest = text;
        while self.rules.len() < MAX_RULES {
            rest = rest.trim_start();
            if rest.is_empty() {
                break;
            }
            if rest.starts_with('@') {
                rest = self.at_rule(rest, &media, nesting);
                continue;
            }
            let Some(open) = rest.find('{') else { break };
            let prelude = &rest[..open];
            // A block a sheet leaves open ends with the sheet.
            let close = block_end(&rest[open..]).map_or(rest.len(), |close| open + close);
            let block = &rest[open + 1..close];
            rest = rest.get(close + 1..).unwrap_or_default();
            // One selector of a list that can't be read is a list that can't be.
            let selectors = split_outside(prelude, ',').map(Selector::parse).collect::<Option<Vec<_>>>();
            let declarations: Rc<[Declaration]> = super::declarations(block).into();
            if declarations.is_empty() {
                continue;
            }
            let bytes = declarations.iter().map(|declared| declared.property.len() + declared.value.len()).sum();
            let place = *place.get_or_insert_with(|| {
                self.media.iter().position(|known| *known == media).unwrap_or_else(|| {
                    self.media.push(media.clone());
                    self.media.len() - 1
                })
            });
            for selector in selectors.into_iter().flatten().take(MAX_RULES - self.rules.len()) {
                self.uses_siblings |= selector.uses_siblings();
                self.file(Rule { selector, media: place, declarations: declarations.clone(), bytes });
            }
        }
    }

    /// Reads the at-rule `text` starts with, among rules that apply where `media` holds. What
    /// follows it.
    fn at_rule<'t>(&mut self, text: &'t str, media: &Media, nesting: usize) -> &'t str {
        let Some((name, prelude, block)) = at_rule_parts(text) else { return skip_at_rule(text) };
        let inner = match name.to_ascii_lowercase().as_str() {
            "media" => Media::of(prelude).within(media),
            "supports" if is_supported(prelude) => media.clone(),
            "layer" => media.clone(),
            _ => return skip_at_rule(text),
        };
        let close = block_end(block).unwrap_or(block.len());
        self.add_group(&block[1..close], inner, nesting + 1);
        block.get(close + 1..).unwrap_or_default()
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

    /// The widths its rules tell windows apart at, each with how many of them do.
    pub fn widths(&self) -> HashMap<Px, usize> {
        let mut rules = vec![0; self.media.len()];
        self.rules.iter().for_each(|rule| rules[rule.media] += 1);
        let mut widths = HashMap::new();
        for (media, rules) in self.media.iter().zip(rules) {
            for width in media.widths() {
                *widths.entry(width).or_default() += rules;
            }
        }
        widths
    }

    /// The sheet as `window` applies it.
    pub fn view(&self, window: Window) -> View<'_> {
        View { sheet: self, holds: self.media.iter().map(|media| media.holds(window)).collect() }
    }
}

/// A page's sheets as one window applies them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct View<'s> {
    sheet: &'s Sheet,
    /// Whether each of the sheet's media holds there.
    holds: Vec<bool>,
}

impl PartialEq for Sheet {
    /// A page has one, so two are the same only where they are the same one.
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for Sheet {}

/// The declarations of the rules an element matches, each kind in cascade order: by specificity,
/// then by rule order.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Matched<'s> {
    pub element: Vec<&'s [Declaration]>,
    /// Those that style the box made before what it holds, and the one after it.
    pub before: Vec<&'s [Declaration]>,
    pub after: Vec<&'s [Declaration]>,
}

impl<'s> View<'s> {
    pub fn sheet(&self) -> &'s Sheet {
        self.sheet
    }

    /// The declarations of every rule that applies and `element` matches, `siblings` being its
    /// preceding closed siblings in its parent and `ancestors` holding it nearest last (the nearest
    /// [`MAX_ANCESTORS`] are looked among). `None` once `budget` runs out.
    pub fn matching(
        &self,
        element: &Element<'_>,
        siblings: &VecDeque<Element<'_>>,
        ancestors: &[Ancestor<'_>],
        budget: &mut Budget,
    ) -> Option<Matched<'s>> {
        let sheet = self.sheet;
        let ancestors = &ancestors[ancestors.len().saturating_sub(MAX_ANCESTORS)..];
        let mut candidates: Vec<usize> = Vec::new();
        let shelves = element.id.iter().filter_map(|id| sheet.by_id.get(*id));
        let shelves = shelves.chain(element.classes.iter().filter_map(|class| sheet.by_class.get(*class)));
        for shelf in shelves.chain(sheet.by_name.get(element.name)).chain([&sheet.any]) {
            candidates.extend(shelf);
        }
        candidates.sort_unstable();
        candidates.dedup();
        let around = ancestors.iter().fold(Called::default(), |around, outer| around.and(outer.element.called));
        let mut found: Vec<&'s Rule> = Vec::new();
        for rule in candidates.into_iter().map(|place| &sheet.rules[place]).filter(|rule| self.holds[rule.media]) {
            if !budget.spend() {
                return None;
            }
            if around.lacks(rule.selector.around) {
                continue;
            }
            if rule.selector.matches(element, siblings, ancestors, budget)? {
                if !budget.give(rule.bytes) {
                    return None;
                }
                found.push(rule);
            }
        }
        // Stable, so rules that weigh alike stay in the sheets' order.
        found.sort_by_key(|rule| rule.selector.specificity);
        let mut matched = Matched::default();
        for rule in found {
            let into = match rule.selector.generated {
                None => &mut matched.element,
                Some(Generated::Before) => &mut matched.before,
                Some(Generated::After) => &mut matched.after,
            };
            into.push(&rule.declarations);
        }
        Some(matched)
    }
}

/// Whether Ore reads what an `@supports` rule asks for: declarations it takes something from.
fn is_supported(condition: &str) -> bool {
    let Some(pieces) = conditions::pieces(condition) else { return false };
    let read = |feature: &str| {
        let supported = feature.split_once(':').is_some_and(|(property, value)| {
            let mut declared = Declared::default();
            declared.apply(&property.trim().to_ascii_lowercase(), value.trim());
            declared != Declared::default()
        });
        Condition::<()>::Is(Truth::of(supported))
    };
    conditions::condition(&pieces, true, &read, 0).truth(&|()| false) == Truth::True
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
    closing(text.strip_prefix('{')?, '{', '}').map(|close| close + 1)
}

/// The at-rule `text` starts with, in parts: its name, what it says of its block, and that from its
/// `{` on, with all that follows it. `None` for one with no block (`@import …;`).
pub(crate) fn at_rule_parts(text: &str) -> Option<(&str, &str, &str)> {
    let name_end = text[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).map_or(text.len(), |n| n + 1);
    let (name, after) = (&text[1..name_end], &text[name_end..]);
    let open = after.find(['{', ';']).filter(|&open| after[open..].starts_with('{'))?;
    Some((name, &after[..open], &after[open..]))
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
