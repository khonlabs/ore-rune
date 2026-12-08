//! A page's style sheets (`<style>`): its rules, and which of them an element matches.
//!
//! Selectors of type, class, id and `*`, compounded and joined by descendant and child
//! combinators, are read; a selector using anything else (sibling combinators, attribute tests,
//! pseudo-classes but `:link`) matches nothing, as it targets a particular mail program or a state
//! a message never has. At-rules are skipped whole: their media queries are a phone's layout or a
//! dark theme the page drew for itself, and their fonts and animations are not shown.
//!
//! Reading is linear in the sheet's length. Rules are filed by what the element itself must be
//! (its id, a class, its name), so an element is tried only against rules that can match it; a
//! selector looks at most [`MAX_ANCESTORS`] elements up; and matching a whole page does at most
//! [`MATCHING_BUDGET`] tests, after which its sheets stop applying, so no page can make reading it
//! slow.

use std::collections::HashMap;

use super::Declaration;

/// The most ancestors a selector looks among: deeper than any page's own nesting of boxes.
pub(crate) const MAX_ANCESTORS: usize = 128;

/// The most compound tests matching one page's elements does: many times what a long newsletter
/// with a large sheet needs.
pub(crate) const MATCHING_BUDGET: usize = 4_000_000;

/// The most rules kept from a page's sheets: far more than any message needs, and a bound on the
/// work of matching every element against them.
const MAX_RULES: usize = 4096;

/// The most compounds in a selector kept: `.a .b > td.c` is three.
const MAX_COMPOUNDS: usize = 8;

/// An element as selectors see it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Element {
    /// In lowercase.
    pub name: String,
    pub id: Option<String>,
    pub classes: Vec<String>,
    /// A link: an `a` with an `href`.
    pub link: bool,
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
    fn spend(&mut self) -> bool {
        self.0 = self.0.saturating_sub(1);
        self.0 > 0
    }
}

#[derive(Debug)]
struct Rule {
    selector: Selector,
    /// Where it comes in the sheets: a later rule of the same specificity wins.
    order: usize,
    declarations: std::rc::Rc<[Declaration]>,
}

/// A selector: its compounds as written, outermost first, each with how it relates to the one
/// before it.
#[derive(Clone, Debug, PartialEq)]
struct Selector {
    compounds: Vec<(Compound, Combinator)>,
    /// ids, then classes and pseudo-classes, then types: larger wins.
    specificity: (u16, u16, u16),
}

/// How a compound relates to the one written before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Combinator {
    /// The first compound, which has none before it.
    First,
    /// Anywhere inside it.
    Descendant,
    /// Right inside it.
    Child,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Compound {
    name: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    link: bool,
}

impl Compound {
    fn matches(&self, element: &Element) -> bool {
        self.name.as_ref().is_none_or(|name| *name == element.name)
            && self.id.as_ref().is_none_or(|id| element.id.as_ref() == Some(id))
            && self.classes.iter().all(|class| element.classes.contains(class))
            && (!self.link || element.link)
    }
}

impl Sheet {
    /// Adds the rules of one `<style>` element's text.
    pub fn add(&mut self, text: &str) {
        let text = without_comments(text);
        let mut rest = text.as_str();
        while self.rules.len() < MAX_RULES {
            rest = rest.trim_start();
            if rest.is_empty() {
                break;
            }
            if rest.starts_with('@') {
                rest = skip_at_rule(rest);
                continue;
            }
            let Some(open) = rest.find('{') else { break };
            let prelude = &rest[..open];
            let Some(close) = block_end(&rest[open..]) else { break };
            let block = &rest[open + 1..open + close];
            rest = &rest[open + close + 1..];
            let declarations: std::rc::Rc<[Declaration]> = super::declarations(block).collect();
            if declarations.is_empty() {
                continue;
            }
            for selector in prelude.split(',').filter_map(Selector::parse) {
                if self.rules.len() >= MAX_RULES {
                    break;
                }
                self.file(Rule { selector, order: self.rules.len(), declarations: declarations.clone() });
            }
        }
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

    /// The declarations of every rule `element` matches, `ancestors` holding it nearest last (the
    /// nearest [`MAX_ANCESTORS`] are looked among), in the order they apply: by specificity, then
    /// by where they come in the sheets. `None` once `budget` runs out.
    pub fn matching(
        &self,
        element: &Element,
        ancestors: &[&Element],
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
        for rule in candidates.into_iter().map(|place| &self.rules[place]) {
            if rule.selector.matches(element, ancestors, budget)? {
                matched.push(rule);
            }
        }
        matched.sort_by_key(|rule| (rule.selector.specificity, rule.order));
        Some(matched.into_iter().map(|rule| &*rule.declarations).collect())
    }
}

impl Selector {
    /// One selector of a list; `None` when it uses what this reader doesn't match.
    fn parse(text: &str) -> Option<Self> {
        let mut compounds = Vec::new();
        let mut combinator = Combinator::First;
        let mut rest = text.trim();
        while !rest.is_empty() {
            if compounds.len() >= MAX_COMPOUNDS {
                return None;
            }
            let end = rest.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(rest.len());
            compounds.push((Compound::parse(&rest[..end])?, combinator));
            let after = rest[end..].trim_start();
            (combinator, rest) = match after.strip_prefix('>') {
                Some(child) => (Combinator::Child, child.trim_start()),
                None => (Combinator::Descendant, after),
            };
            if combinator == Combinator::Child && rest.is_empty() {
                return None;
            }
        }
        if compounds.is_empty() {
            return None;
        }
        let specificity = compounds.iter().fold((0, 0, 0), |(ids, classes, types), (compound, _)| {
            (
                ids + u16::from(compound.id.is_some()),
                classes + compound.classes.len() as u16 + u16::from(compound.link),
                types + u16::from(compound.name.is_some()),
            )
        });
        Some(Self { compounds, specificity })
    }

    /// Whether `element`, inside `ancestors` (nearest last), matches; `None` once `budget` runs
    /// out.
    fn matches(&self, element: &Element, ancestors: &[&Element], budget: &mut Budget) -> Option<bool> {
        let last = self.compounds.len() - 1;
        if !budget.spend() {
            return None;
        }
        if !self.compounds[last].0.matches(element) {
            return Some(false);
        }
        if last == 0 {
            return Some(true);
        }
        // Which (compound, ancestors within) pairs already failed: matching stays bounded by
        // their number however the selector and the page nest.
        let mut failed = vec![false; last * (ancestors.len() + 1)];
        self.matches_outward(last, ancestors, ancestors.len(), &mut failed, budget)
    }

    /// Whether the compounds before `inner` match among `ancestors[..within]`, the ancestors of the
    /// element `inner` matched; `None` once `budget` runs out.
    fn matches_outward(
        &self,
        inner: usize,
        ancestors: &[&Element],
        within: usize,
        failed: &mut [bool],
        budget: &mut Budget,
    ) -> Option<bool> {
        if inner == 0 {
            return Some(true);
        }
        let slot = (inner - 1) * (ancestors.len() + 1) + within;
        if failed[slot] {
            return Some(false);
        }
        let outer = &self.compounds[inner - 1].0;
        let candidates = match self.compounds[inner].1 {
            Combinator::Child => within.checked_sub(1).map_or(0..0, |parent| parent..within),
            Combinator::Descendant | Combinator::First => 0..within,
        };
        let mut found = false;
        for index in candidates.rev() {
            if !budget.spend() {
                return None;
            }
            if outer.matches(ancestors[index]) && self.matches_outward(inner - 1, ancestors, index, failed, budget)? {
                found = true;
                break;
            }
        }
        failed[slot] = !found;
        Some(found)
    }
}

impl Compound {
    /// `td.cell#main`; `None` for a compound using what this reader doesn't match.
    fn parse(text: &str) -> Option<Self> {
        let mut compound = Self::default();
        let name_end = text.find(['.', '#', ':', '[']).unwrap_or(text.len());
        let name = &text[..name_end];
        match name {
            "" | "*" => {}
            name if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => {
                compound.name = Some(name.to_ascii_lowercase());
            }
            _ => return None,
        }
        let mut rest = &text[name_end..];
        while let Some(marker) = rest.chars().next() {
            let body = &rest[1..];
            let end = body.find(['.', '#', ':', '[']).unwrap_or(body.len());
            let word = &body[..end];
            if marker != ':' && (word.is_empty() || !word.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_'))
            {
                return None;
            }
            match marker {
                '.' => compound.classes.push(word.to_owned()),
                '#' => compound.id = Some(word.to_owned()),
                ':' if word.eq_ignore_ascii_case("link") || word.eq_ignore_ascii_case("any-link") => {
                    compound.link = true;
                }
                _ => return None,
            }
            rest = &body[end..];
        }
        Some(compound)
    }
}

/// `text` without its `/* … */` comments; an unclosed one runs to the end.
fn without_comments(text: &str) -> String {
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
fn block_end(text: &str) -> Option<usize> {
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
fn skip_at_rule(text: &str) -> &str {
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
