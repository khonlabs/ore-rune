//! CSS selectors that apply to static mail HTML: type, `#id`, `.class`, `*`, attribute tests
//! (`[width]`, `[align="right" i]`, `[class*="col-"]`…), structural and link pseudo-classes
//! (`:root`, `:link`, `:any-link`, `:empty`, `:first-child`, `:last-child`, `:only-child`,
//! `:nth-child(…)`, `:nth-last-child(…)`, `:first-of-type`, `:last-of-type`, `:only-of-type`,
//! `:nth-of-type(…)`, `:nth-last-of-type(…)`, and `:not(…)`), joined by descendant (` `), child
//! (`>`), next-sibling (`+`) and subsequent-sibling (`~`) combinators.
//!
//! Interactive states (`:hover`, `:focus`), pseudo-elements (`::before`, `::after`) and unknown
//! selectors return `None` when parsed, leaving the other selectors in a comma-separated list
//! intact.

use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

use super::sheet::{Budget, Element};

/// The most compounds kept in one selector: `.a .b > tr + tr > td.c` is five.
const MAX_COMPOUNDS: usize = 10;

/// How a compound relates to the compound written before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Combinator {
    /// Outermost compound in the selector.
    First,
    /// `A B`: anywhere inside `A`.
    Descendant,
    /// `A > B`: direct child of `A`.
    Child,
    /// `A + B`: immediately following element sibling of `A`.
    NextSibling,
    /// `A ~ B`: any following element sibling of `A`.
    SubsequentSibling,
}

/// One parsed selector and its CSS specificity `(ids, classes_attrs_pseudos, types)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Selector {
    pub(crate) compounds: Vec<(Compound, Combinator)>,
    pub(crate) specificity: (u16, u16, u16),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Compound {
    pub(crate) name: Option<String>,
    pub(crate) id: Option<String>,
    pub(crate) classes: Vec<String>,
    pub(crate) attributes: Vec<AttrMatcher>,
    pub(crate) pseudos: Vec<Pseudo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AttrMatcher {
    name: String,
    op: Option<(AttrOp, String, bool)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AttrOp {
    Exact,
    Word,
    DashPrefix,
    Prefix,
    Suffix,
    Substring,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pseudo {
    Link,
    Root,
    Empty,
    NthChild { step: i32, offset: i32, from_end: bool, of_type: bool },
    Only { of_type: bool },
    Not(Box<Compound>),
}

/// An open ancestor on the stack together with the element children that already closed directly
/// inside it (oldest first, newest last), used to answer `+` and `~` combinators at any depth.
#[derive(Clone, Copy)]
pub(crate) struct Ancestor<'a> {
    pub element: &'a Element,
    pub closed_children: &'a VecDeque<Rc<Element>>,
}

impl Selector {
    pub fn uses_siblings(&self) -> bool {
        self.compounds.iter().any(|(_, comb)| matches!(comb, Combinator::NextSibling | Combinator::SubsequentSibling))
    }

    /// Parses one selector; `None` when it uses syntax or pseudo-classes a mail reader never
    /// matches.
    pub fn parse(text: &str) -> Option<Self> {
        let mut compounds = Vec::new();
        let mut combinator = Combinator::First;
        let mut rest = text.trim();
        while !rest.is_empty() {
            if compounds.len() >= MAX_COMPOUNDS {
                return None;
            }
            let end = compound_end(rest)?;
            if end == 0 {
                return None;
            }
            compounds.push((Compound::parse(&rest[..end], true)?, combinator));
            let after = rest[end..].trim_start();
            if after.is_empty() {
                break;
            }
            (combinator, rest) = match after.as_bytes().first().copied() {
                Some(b'>') => (Combinator::Child, after[1..].trim_start()),
                Some(b'+') => (Combinator::NextSibling, after[1..].trim_start()),
                Some(b'~') => (Combinator::SubsequentSibling, after[1..].trim_start()),
                _ => (Combinator::Descendant, after),
            };
            if rest.is_empty() {
                return None;
            }
        }
        if compounds.is_empty() {
            return None;
        }
        let specificity = compounds.iter().fold((0, 0, 0), |acc, (compound, _)| add_spec(acc, compound.specificity()));
        Some(Self { compounds, specificity })
    }

    /// Whether `element` (whose preceding closed siblings in its parent are `siblings`, and whose
    /// open ancestors are `ancestors` nearest last) matches; `None` once `budget` runs out.
    pub fn matches(
        &self,
        element: &Element,
        siblings: &VecDeque<Rc<Element>>,
        ancestors: &[Ancestor<'_>],
        budget: &mut Budget,
    ) -> Option<bool> {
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
        if !self.uses_siblings() {
            let mut failed = vec![false; last * (ancestors.len() + 1)];
            return self.matches_ancestors(last, ancestors, ancestors.len(), &mut failed, budget);
        }
        let mut failed = HashSet::new();
        self.matches_with_siblings(last, Target::Current { siblings }, ancestors, &mut failed, budget)
    }

    /// Fast memoized upward walk for selectors with only descendant and child combinators.
    fn matches_ancestors(
        &self,
        inner: usize,
        ancestors: &[Ancestor<'_>],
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
            Combinator::NextSibling | Combinator::SubsequentSibling => 0..0,
        };
        let mut found = false;
        for index in candidates.rev() {
            if !budget.spend() {
                return None;
            }
            if outer.matches(ancestors[index].element)
                && self.matches_ancestors(inner - 1, ancestors, index, failed, budget)?
            {
                found = true;
                break;
            }
        }
        failed[slot] = !found;
        Some(found)
    }

    /// General memoized matcher supporting `+` and `~` alongside `>` and descendant combinators.
    fn matches_with_siblings(
        &self,
        inner: usize,
        target: Target<'_>,
        ancestors: &[Ancestor<'_>],
        failed: &mut HashSet<(u8, u16, u16)>,
        budget: &mut Budget,
    ) -> Option<bool> {
        if inner == 0 {
            return Some(true);
        }
        let within = target.within(ancestors.len());
        let key = (inner as u8, within as u16, target.memo_slot());
        if failed.contains(&key) {
            return Some(false);
        }
        let outer = &self.compounds[inner - 1].0;
        let matched = match self.compounds[inner].1 {
            Combinator::First => Some(true),
            Combinator::Child => 'arm: {
                let Some(parent) = within.checked_sub(1) else { break 'arm Some(false) };
                if !budget.spend() {
                    break 'arm None;
                }
                if !outer.matches(ancestors[parent].element) {
                    break 'arm Some(false);
                }
                self.matches_with_siblings(inner - 1, Target::Ancestor(parent), ancestors, failed, budget)
            }
            Combinator::Descendant => 'arm: {
                for index in (0..within).rev() {
                    if !budget.spend() {
                        break 'arm None;
                    }
                    if outer.matches(ancestors[index].element)
                        && self.matches_with_siblings(inner - 1, Target::Ancestor(index), ancestors, failed, budget)?
                    {
                        break 'arm Some(true);
                    }
                }
                Some(false)
            }
            Combinator::NextSibling => 'arm: {
                let Some((siblings, sib_idx)) = target.siblings(ancestors) else { break 'arm Some(false) };
                let Some(prev) = sib_idx.checked_sub(1) else { break 'arm Some(false) };
                if !budget.spend() {
                    break 'arm None;
                }
                if !outer.matches(&siblings[prev]) {
                    break 'arm Some(false);
                }
                self.matches_with_siblings(
                    inner - 1,
                    Target::Sibling { within, siblings, at: prev },
                    ancestors,
                    failed,
                    budget,
                )
            }
            Combinator::SubsequentSibling => 'arm: {
                let Some((siblings, sib_idx)) = target.siblings(ancestors) else { break 'arm Some(false) };
                for prev in (0..sib_idx).rev() {
                    if !budget.spend() {
                        break 'arm None;
                    }
                    if outer.matches(&siblings[prev])
                        && self.matches_with_siblings(
                            inner - 1,
                            Target::Sibling { within, siblings, at: prev },
                            ancestors,
                            failed,
                            budget,
                        )?
                    {
                        break 'arm Some(true);
                    }
                }
                Some(false)
            }
        }?;
        if !matched {
            failed.insert(key);
        }
        Some(matched)
    }
}

/// Which element `inner` matched while walking leftwards across a selector.
#[derive(Clone, Copy)]
enum Target<'a> {
    /// The subject element currently being styled.
    Current { siblings: &'a VecDeque<Rc<Element>> },
    /// Open ancestor `ancestors[index]`.
    Ancestor(usize),
    /// Preceding closed sibling `siblings[at]` whose open parent is `ancestors[within - 1]`.
    Sibling { within: usize, siblings: &'a VecDeque<Rc<Element>>, at: usize },
}

impl<'a> Target<'a> {
    fn memo_slot(self) -> u16 {
        match self {
            Self::Current { .. } => u16::MAX,
            Self::Ancestor(_) => u16::MAX - 1,
            Self::Sibling { at, .. } => at as u16,
        }
    }

    /// Number of open ancestors strictly above this target.
    fn within(self, total_ancestors: usize) -> usize {
        match self {
            Self::Current { .. } => total_ancestors,
            Self::Ancestor(index) => index,
            Self::Sibling { within, .. } => within,
        }
    }

    /// The closed sibling deque of this target's parent, and this target's slot after the preceding
    /// siblings (`siblings[..slot]` are the preceding siblings).
    fn siblings(self, ancestors: &'a [Ancestor<'a>]) -> Option<(&'a VecDeque<Rc<Element>>, usize)> {
        match self {
            Self::Current { siblings } => Some((siblings, siblings.len())),
            Self::Ancestor(index) => {
                let parent = index.checked_sub(1)?;
                let siblings = ancestors[parent].closed_children;
                Some((siblings, siblings.len()))
            }
            Self::Sibling { siblings, at, .. } => Some((siblings, at)),
        }
    }
}

impl Compound {
    pub fn matches(&self, element: &Element) -> bool {
        self.name.as_ref().is_none_or(|name| *name == element.name)
            && self.id.as_ref().is_none_or(|id| element.id.as_ref() == Some(id))
            && self.classes.iter().all(|class| element.classes.contains(class))
            && self.attributes.iter().all(|attr| attr.matches(element))
            && self.pseudos.iter().all(|pseudo| pseudo.matches(element))
    }

    fn specificity(&self) -> (u16, u16, u16) {
        let mut spec = (
            u16::from(self.id.is_some()),
            self.classes.len() as u16 + self.attributes.len() as u16,
            u16::from(self.name.is_some()),
        );
        for pseudo in &self.pseudos {
            match pseudo {
                Pseudo::Not(inner) => spec = add_spec(spec, inner.specificity()),
                _ => spec.1 += 1,
            }
        }
        spec
    }

    /// Parses one compound (`td.cell#main[align="right"]:first-child`); `allow_not` prevents nested
    /// `:not(:not(…))`.
    fn parse(text: &str, allow_not: bool) -> Option<Self> {
        if text.is_empty() {
            return None;
        }
        let mut compound = Self::default();
        let name_end = text.find(['.', '#', ':', '[']).unwrap_or(text.len());
        let name = &text[..name_end];
        match name {
            "" | "*" => {}
            name if is_ident(name) => compound.name = Some(name.to_ascii_lowercase()),
            _ => return None,
        }
        let mut rest = &text[name_end..];
        while let Some(marker) = rest.chars().next() {
            match marker {
                '.' | '#' => {
                    let body = &rest[1..];
                    let end = next_token_boundary(body);
                    let word = &body[..end];
                    if !is_ident(word) {
                        return None;
                    }
                    if marker == '.' {
                        compound.classes.push(word.to_owned());
                    } else {
                        compound.id = Some(word.to_owned());
                    }
                    rest = &body[end..];
                }
                '[' => {
                    let close = bracket_end(&rest[1..], '[', ']')?;
                    compound.attributes.push(AttrMatcher::parse(&rest[1..1 + close])?);
                    rest = &rest[1 + close + 1..];
                }
                ':' => {
                    // Pseudo-elements (`::before`, `:before`, `:after`) don't exist in Document.
                    let body = rest.strip_prefix(':')?;
                    if body.starts_with(':') {
                        return None;
                    }
                    let (pseudo, after) = Pseudo::parse(body, allow_not)?;
                    compound.pseudos.push(pseudo);
                    rest = after;
                }
                _ => return None,
            }
        }
        Some(compound)
    }
}

impl AttrMatcher {
    fn parse(inside: &str) -> Option<Self> {
        let inside = inside.trim();
        if inside.is_empty() {
            return None;
        }
        let op_at = inside.find(['=', '~', '|', '^', '$', '*']);
        let Some(at) = op_at else {
            return is_ident(inside).then(|| Self { name: inside.to_ascii_lowercase(), op: None });
        };
        let name = inside[..at].trim();
        if !is_ident(name) {
            return None;
        }
        let after_name = &inside[at..];
        const OPS: [(&str, AttrOp); 6] = [
            ("~=", AttrOp::Word),
            ("|=", AttrOp::DashPrefix),
            ("^=", AttrOp::Prefix),
            ("$=", AttrOp::Suffix),
            ("*=", AttrOp::Substring),
            ("=", AttrOp::Exact),
        ];
        let (op, val_rest) = OPS.iter().find_map(|&(pat, op)| after_name.strip_prefix(pat).map(|r| (op, r)))?;
        let (value, ignore_case) = parse_attr_value(val_rest.trim())?;
        Some(Self { name: name.to_ascii_lowercase(), op: Some((op, value, ignore_case)) })
    }

    fn matches(&self, element: &Element) -> bool {
        let Some(actual) = element.attribute(&self.name) else { return false };
        let Some((op, expected, ignore_case)) = &self.op else { return true };
        let (actual_cmp, expected_cmp);
        let (a, e) = if *ignore_case {
            actual_cmp = actual.to_ascii_lowercase();
            expected_cmp = expected.to_ascii_lowercase();
            (actual_cmp.as_str(), expected_cmp.as_str())
        } else {
            (actual, expected.as_str())
        };
        match op {
            AttrOp::Exact => a == e,
            AttrOp::Word => !e.is_empty() && a.split_ascii_whitespace().any(|w| w == e),
            AttrOp::DashPrefix => a == e || (a.starts_with(e) && a.as_bytes().get(e.len()) == Some(&b'-')),
            AttrOp::Prefix => !e.is_empty() && a.starts_with(e),
            AttrOp::Suffix => !e.is_empty() && a.ends_with(e),
            AttrOp::Substring => !e.is_empty() && a.contains(e),
        }
    }
}

fn parse_attr_value(rest: &str) -> Option<(String, bool)> {
    if let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        let after_open = &rest[1..];
        let close = after_open.find(quote)?;
        let value = after_open[..close].to_owned();
        let flag = after_open[close + 1..].trim();
        let ignore_case = match flag {
            "" | "s" | "S" => false,
            "i" | "I" => true,
            _ => return None,
        };
        return Some((value, ignore_case));
    }
    let mut parts = rest.split_ascii_whitespace();
    let value = parts.next()?.to_owned();
    let ignore_case = match parts.next() {
        None | Some("s" | "S") => false,
        Some("i" | "I") => true,
        Some(_) => return None,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((value, ignore_case))
}

impl Pseudo {
    fn parse(body: &str, allow_not: bool) -> Option<(Self, &str)> {
        let end = next_pseudo_name_end(body);
        let name = body[..end].to_ascii_lowercase();
        let after_name = &body[end..];
        if let Some(after_paren) = after_name.strip_prefix('(') {
            let close = bracket_end(after_paren, '(', ')')?;
            let arg = after_paren[..close].trim();
            let tail = &after_paren[close + 1..];
            let pseudo = match name.as_str() {
                "not" if allow_not => Self::Not(Box::new(Compound::parse(arg, false)?)),
                "nth-child" => parse_nth(arg, false, false)?,
                "nth-last-child" => parse_nth(arg, true, false)?,
                "nth-of-type" => parse_nth(arg, false, true)?,
                "nth-last-of-type" => parse_nth(arg, true, true)?,
                _ => return None,
            };
            return Some((pseudo, tail));
        }
        let pseudo = match name.as_str() {
            "link" | "any-link" => Self::Link,
            "root" => Self::Root,
            "empty" => Self::Empty,
            "first-child" => Self::NthChild { step: 0, offset: 1, from_end: false, of_type: false },
            "last-child" => Self::NthChild { step: 0, offset: 1, from_end: true, of_type: false },
            "only-child" => Self::Only { of_type: false },
            "first-of-type" => Self::NthChild { step: 0, offset: 1, from_end: false, of_type: true },
            "last-of-type" => Self::NthChild { step: 0, offset: 1, from_end: true, of_type: true },
            "only-of-type" => Self::Only { of_type: true },
            _ => return None,
        };
        Some((pseudo, after_name))
    }

    fn matches(&self, element: &Element) -> bool {
        match self {
            Self::Link => element.link,
            Self::Root => element.root,
            Self::Empty => element.empty,
            Self::Only { of_type } => {
                let count = if *of_type { element.type_count } else { element.child_count };
                count == 1
            }
            Self::NthChild { step, offset, from_end, of_type } => {
                let (index, count) = if *of_type {
                    (element.type_index, element.type_count)
                } else {
                    (element.child_index, element.child_count)
                };
                if index == 0 || count == 0 {
                    return false;
                }
                let pos = if *from_end { (count + 1).saturating_sub(index) as i32 } else { index as i32 };
                matches_an_plus_b(pos, *step, *offset)
            }
            Self::Not(inner) => !inner.matches(element),
        }
    }
}

/// Parses `odd`, `even`, `3`, `2n`, `2n+1`, `-n+3`, etc.
fn parse_nth(arg: &str, from_end: bool, of_type: bool) -> Option<Pseudo> {
    let clean: String = arg.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let lower = clean.to_ascii_lowercase();
    let (step, offset) = match lower.as_str() {
        "odd" => (2, 1),
        "even" => (2, 0),
        s => match s.split_once('n') {
            None => (0, s.parse::<i32>().ok()?),
            Some((a, b)) => {
                let step = match a {
                    "" | "+" => 1,
                    "-" => -1,
                    a => a.parse::<i32>().ok()?,
                };
                let offset = if b.is_empty() { 0 } else { b.parse::<i32>().ok()? };
                (step, offset)
            }
        },
    };
    Some(Pseudo::NthChild { step, offset, from_end, of_type })
}

fn matches_an_plus_b(pos: i32, step: i32, offset: i32) -> bool {
    if step == 0 {
        return pos == offset;
    }
    let diff = pos - offset;
    (diff == 0 || (diff > 0) == (step > 0)) && diff % step == 0
}

fn add_spec(a: (u16, u16, u16), b: (u16, u16, u16)) -> (u16, u16, u16) {
    (a.0.saturating_add(b.0), a.1.saturating_add(b.1), a.2.saturating_add(b.2))
}

fn is_ident(word: &str) -> bool {
    !word.is_empty() && word.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

fn next_token_boundary(text: &str) -> usize {
    text.find(['.', '#', ':', '[']).unwrap_or(text.len())
}

fn next_pseudo_name_end(text: &str) -> usize {
    text.find(['.', '#', ':', '[', '(']).unwrap_or(text.len())
}

/// Byte offset where the current compound selector ends (at whitespace or `>`, `+`, `~` outside
/// `[…]` and `(…)`).
fn compound_end(text: &str) -> Option<usize> {
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut quote: Option<char> = None;
    for (index, c) in text.char_indices() {
        match (quote, c) {
            (Some(open), ch) if ch == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '[') => bracket += 1,
            (None, ']') => bracket = bracket.saturating_sub(1),
            (None, '(') => paren += 1,
            (None, ')') => paren = paren.saturating_sub(1),
            (None, c) if paren == 0 && bracket == 0 && (c.is_whitespace() || matches!(c, '>' | '+' | '~')) => {
                return Some(index);
            }
            _ => {}
        }
    }
    (paren == 0 && bracket == 0 && quote.is_none()).then_some(text.len())
}

/// Closing delimiter index matching `open_ch` right before `text`, skipping quoted strings.
fn bracket_end(text: &str, open_ch: char, close_ch: char) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    for (index, c) in text.char_indices() {
        match (quote, c) {
            (Some(q), ch) if ch == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, ch) if ch == open_ch => depth += 1,
            (None, ch) if ch == close_ch && depth == 0 => return Some(index),
            (None, ch) if ch == close_ch => depth -= 1,
            _ => {}
        }
    }
    None
}
