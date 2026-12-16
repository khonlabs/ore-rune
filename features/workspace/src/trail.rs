//! Where the person has been in a tab, to go back to and forward again, as in a browser.

use ore_core::{MessageId, Scope, Selection};

/// The most places a tab remembers behind the one it is at.
const MOST: usize = 50;

/// One place in the mail: what the list showed, and the message open beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visit {
    pub scope: Scope,
    pub open: Option<MessageId>,
}

impl Visit {
    /// Where the person is with `selection` chosen in `scope`: nowhere of its own while several
    /// messages are, which are chosen to act on rather than to read.
    pub fn of(scope: Scope, selection: &Selection) -> Option<Self> {
        match selection {
            Selection::None | Selection::Closed(_) => Some(Self { scope, open: None }),
            Selection::One(open) => Some(Self { scope, open: Some(*open) }),
            Selection::Several(_) => None,
        }
    }
}

/// The places behind and ahead of the one the person is at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trail {
    /// The last one left at the end.
    past: Vec<Visit>,
    at: Option<Visit>,
    /// The next one at the end: what going back left.
    ahead: Vec<Visit>,
}

impl Trail {
    /// The person is at `visit`: come to from where they were, which is behind them now, with
    /// nothing ahead.
    pub(crate) fn follow(&mut self, visit: Visit) {
        if self.at == Some(visit) {
            return;
        }
        if let Some(left) = self.at.replace(visit) {
            self.past.push(left);
            let over = self.past.len().saturating_sub(MOST);
            self.past.drain(..over);
        }
        self.ahead.clear();
    }

    pub(crate) fn can_go(&self, way: Way) -> bool {
        match way {
            Way::Back => !self.past.is_empty(),
            Way::Forward => !self.ahead.is_empty(),
        }
    }

    /// Goes one place `way`: where to, if there is one.
    pub(crate) fn go(&mut self, way: Way) -> Option<Visit> {
        let (from, to) = match way {
            Way::Back => (&mut self.past, &mut self.ahead),
            Way::Forward => (&mut self.ahead, &mut self.past),
        };
        let visit = from.pop()?;
        to.extend(self.at.replace(visit));
        Some(visit)
    }
}

/// Which way along the trail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Back,
    Forward,
}

#[cfg(test)]
mod tests;
