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
}

/// What a draft lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// What the message it answers says, but for its preview where it quotes or forwards that.
    pub text: bool,
    /// Files: of the message it forwards, or of the draft it is a copy of, that couldn't be read, or the
    /// person's own, still on their way into it as its composer closed.
    pub files: Missing,
}

impl LeftOut {
    pub fn is_nothing(&self) -> bool {
        *self == Self::default()
    }
}

impl Draft {
    /// What it goes without as it stands, that whoever gets it is to know of: a file the person attached
    /// since, by the name of one it lacked, is lacked no more, and a reply that quotes a preview says enough
    /// of a message they have.
    pub(super) fn lacks(&self) -> LeftOut {
        let LeftOut { text, files } = self.left_out.clone();
        let text = text && self.enclosure.as_ref().is_none_or(|enclosure| enclosure.kind == Enclosed::Forward);
        let files = match files {
            Missing::Named(mut names) => {
                names.retain(|name| !self.files.iter().any(|file| file.name == *name));
                Missing::named(names)
            }
            files => files,
        };
        LeftOut { text, files }
    }
}
