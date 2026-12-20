//! How much of each message the message list's rows show ([`Density`]): in full, who wrote it,
//! its subject and the start of what it says, or compact, a line to a message so more of them fit
//! at a glance. Which the person reads by is theirs to choose.

/// How much of each message a row of the message list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Density {
    /// Three lines: who wrote it and when, its subject, and the start of what it says.
    #[default]
    Full,
    /// One line: who wrote it, its subject and when, with no preview of what it says.
    Compact,
}

impl Density {
    /// Every density, in the order Settings offers them.
    pub const ALL: [Self; 2] = [Self::Full, Self::Compact];

    /// What Settings calls it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Full => "Full",
            Self::Compact => "Compact",
        }
    }

    /// The name it is kept under. Never changed: a choice an earlier Ore kept reads by it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Compact => "compact",
        }
    }

    /// The density kept as `name`, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|density| density.name() == name)
    }
}

#[cfg(test)]
mod tests;
