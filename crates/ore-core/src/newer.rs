//! Mail newer than the top of the message list. What comes in on its own while the person reads
//! further down lands above the rows they read, out of view; how it is brought to them is theirs to
//! choose ([`Reveal`]). Neither way opens or chooses anything.

/// How the message list brings the person mail newer than its top, come in while they read further
/// down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Reveal {
    /// A button floats at the foot of the list saying how many messages came, and pressing it goes
    /// up to them.
    #[default]
    Button,
    /// The list goes up to them on its own.
    Scroll,
}

impl Reveal {
    /// Every way, in the order Settings offers them.
    pub const ALL: [Self; 2] = [Self::Button, Self::Scroll];

    /// What Settings calls it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Button => "Show Button",
            Self::Scroll => "Scroll Up",
        }
    }

    /// The name it is kept under. Never changed: a choice an earlier Ore kept reads by it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Scroll => "scroll",
        }
    }

    /// The way kept as `name`, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reveal| reveal.name() == name)
    }
}

#[cfg(test)]
mod tests;
