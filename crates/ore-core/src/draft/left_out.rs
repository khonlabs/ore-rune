//! What a message goes without that it was to have: whoever gets it can't tell that anything is missing.
//! A draft keeps it, for the person to be asked before it goes ([`Doubt::Incomplete`](super::Doubt::Incomplete)),
//! however long after, and from wherever they send it.

use super::Draft;
use crate::Enclosed;

/// Which files couldn't be had.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Missing {
    /// None: all that were asked for were.
    #[default]
    Nothing,
    /// These, by name.
    Named(Vec<String>),
    /// All of a message's, by no name: its server lists them only with the message whole.
    Unnamed,
}

impl Missing {
    /// Files called `names`: nothing where there are none.
    pub fn named(names: Vec<String>) -> Self {
        if names.is_empty() { Self::Nothing } else { Self::Named(names) }
    }

    /// These and files called `names` as well. Those of no name are asked about all the same, and stay so.
    #[must_use]
    pub fn and(self, names: Vec<String>) -> Self {
        match self {
            Self::Nothing => Self::named(names),
            Self::Named(were) => Self::Named([were, names].concat()),
            Self::Unnamed => Self::Unnamed,
        }
    }

    /// The person put in a file called `name`: one it was missing by that name is missing no more. It is only
    /// one, for a message can have more than one file of a name; and a file that was there already, by the
    /// name of one still missing, isn't that one.
    pub fn supply(&mut self, name: &str) {
        let Self::Named(names) = self else { return };
        if let Some(at) = names.iter().position(|missing| missing == name) {
            names.remove(at);
            *self = Self::named(std::mem::take(names));
        }
    }
}

/// What a draft lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// What the message it answers says, but for its preview where it quotes or forwards that.
    pub text: bool,
    /// Files: of the message it forwards, or of the draft it is a copy of, that couldn't be read, or the
    /// person's own, still on their way into it as its composer closed, pictures among its words too.
    pub files: Missing,
}

impl LeftOut {
    pub fn is_nothing(&self) -> bool {
        *self == Self::default()
    }
}

impl Draft {
    /// What it goes without as it stands, that whoever gets it is to know of: a reply that quotes a preview
    /// says enough of a message they have.
    pub(super) fn lacks(&self) -> LeftOut {
        let quotes = self.enclosure.as_ref().is_some_and(|enclosure| enclosure.kind != Enclosed::Forward);
        LeftOut { text: self.left_out.text && !quotes, files: self.left_out.files.clone() }
    }
}
