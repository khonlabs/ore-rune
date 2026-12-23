//! CSS selectors that apply to static mail HTML: type, `#id`, `.class`, `*`, attribute tests
//! (`[width]`, `[align="right" i]`, `[class*="col-"]`…), structural and link pseudo-classes
//! (`:root`, `:link`, `:empty`, `:checked`, `:first-child`, `:nth-child(…)`, `:last-of-type` and the
//! like), `:not(…)`, `:is(…)` and `:where(…)`, joined by descendant (` `), child (`>`), next-sibling
//! (`+`) and subsequent-sibling (`~`) combinators; and the text a sheet writes before and after an
//! element (`::before`, `::after`).
//!
//! Interactive states (`:hover`, `:focus`) and the parts of an element a browser draws
//! (`::first-line`) match nothing; what no browser knows is no selector when [parsed](parse).

mod parse;

use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

use super::sheet::{Budget, Element};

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
    /// What it styles of the element it matches, where that isn't the element itself.
    pub(crate) generated: Option<Generated>,
}

/// A box a sheet makes in an element, before what it holds or after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Generated {
    Before,
    After,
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
    /// What no element of a page as read is: hovered, focused, drawn a part at a time.
    Never,
    Link,
    Root,
    Empty,
    /// A box ticked, or a choice picked, as the page is written.
    Checked,
    NthChild {
        step: i32,
        offset: i32,
        from_end: bool,
        of_type: bool,
    },
    Only {
        of_type: bool,
    },
    /// None of these.
    Not(Vec<Compound>),
    /// One of these, which weighs nothing where it is written `:where()`.
    Is {
        any: Vec<Compound>,
        weighs: bool,
    },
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
                Pseudo::Is { weighs: false, .. } => {}
                Pseudo::Not(any) | Pseudo::Is { any, .. } => {
                    let most = any.iter().map(Compound::specificity).max().unwrap_or_default();
                    spec = add_spec(spec, most);
                }
                _ => spec.1 += 1,
            }
        }
        spec
    }
}

impl AttrMatcher {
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

impl Pseudo {
    fn matches(&self, element: &Element) -> bool {
        match self {
            Self::Never => false,
            Self::Link => element.link,
            Self::Root => element.root,
            Self::Empty => element.empty,
            Self::Checked => element.name == "input" && element.attribute("checked").is_some(),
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
            Self::Not(any) => !any.iter().any(|one| one.matches(element)),
            Self::Is { any, .. } => any.iter().any(|one| one.matches(element)),
        }
    }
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
