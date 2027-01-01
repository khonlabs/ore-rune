//! Why a provider gave no answer to use, or the credential store wouldn't do as asked with a key.

use std::fmt;

/// Why there is no answer to use, or a key wasn't saved or removed. Each says what the provider or
/// the credential store said, where it said something, and what the person can do; never the key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The assistant isn't ready: no provider is chosen, or the one chosen lacks its key, address
    /// or model.
    NotSetUp,
    /// The provider needs a key, and the credential store keeps none for it.
    NoKey,
    /// The credential store wouldn't give the key: locked, say.
    KeyUnread(String),
    /// The credential store didn't take the key the person gave.
    KeyUnsaved(String),
    /// The credential store didn't forget the key the person removed.
    KeyUnremoved(String),
    /// The provider didn't take the key: wrong, revoked, or not allowed to do this.
    KeyRefused(String),
    /// The provider has no such model, or the server's address is wrong.
    NoModel(String),
    /// The provider is holding the person's requests back: too many at once, or no credit left.
    Limited(String),
    /// What was asked is longer than the model reads at once.
    TooLong(String),
    /// The provider is busy or down for the moment.
    Busy(String),
    /// The model wouldn't answer this.
    Declined,
    /// The model answered with nothing.
    Empty,
    /// The model ran out of room before it finished: what it wrote until then.
    CutShort(String),
    /// The provider refused what was asked, for another reason it gives.
    Refused(String),
    /// The provider couldn't be reached: no connection, no such server, or one Ore doesn't trust.
    Unreachable(String),
    /// The provider was reached, and its answer never came.
    Unanswered(String),
    /// The provider answered in a way Ore can't read.
    Garbled,
}

impl Failure {
    /// Whether the person sets this right in Settings: the assistant to finish setting up, a key
    /// or a model to change.
    pub fn needs_setup(&self) -> bool {
        matches!(self, Self::NotSetUp | Self::NoKey | Self::KeyRefused(_) | Self::NoModel(_))
    }
}

/// `answer` for the person to read: one cut short says something as far as it goes. What takes the
/// place of their own words doesn't: the rest of them would be lost.
pub fn as_far_as_it_goes(answer: Result<String, Failure>) -> Result<String, Failure> {
    match answer {
        Err(Failure::CutShort(written)) if !written.is_empty() => Ok(written),
        answer => answer,
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSetUp => f.write_str("AI isn’t set up yet. Finish setting it up in Settings."),
            Self::NoKey => f.write_str("There’s no API key for this provider. Add yours in Settings."),
            Self::KeyUnread(why) => write!(f, "Ore couldn’t read your API key{}", said(why)),
            Self::KeyUnsaved(why) => write!(f, "Ore couldn’t save your API key{} Paste it to try again.", said(why)),
            Self::KeyUnremoved(why) => write!(f, "Ore couldn’t remove your API key{} It’s still there.", said(why)),
            Self::KeyRefused(why) => write!(f, "The provider didn’t accept your API key{}", said(why)),
            Self::NoModel(why) => write!(f, "The provider doesn’t offer that model{}", said(why)),
            Self::Limited(why) => write!(f, "The provider is holding your requests back{}", said(why)),
            Self::TooLong(why) => write!(f, "This is more than the model reads at once{}", said(why)),
            Self::Busy(why) => write!(f, "The provider is busy right now{}", said(why)),
            Self::Declined => f.write_str("The model declined to answer this."),
            Self::Empty => f.write_str("The model answered with nothing."),
            Self::CutShort(_) => {
                f.write_str("The answer was longer than the model writes at once, so it stopped partway.")
            }
            Self::Refused(why) => write!(f, "The provider refused{}", said(why)),
            Self::Unreachable(why) => write!(f, "Ore couldn’t reach the provider{}", said(why)),
            Self::Unanswered(why) => write!(f, "The provider’s answer never came{}", said(why)),
            Self::Garbled => f.write_str("Ore couldn’t read the provider’s answer."),
        }
    }
}

/// What the provider said, closing the sentence before it: ": it said this." or ".".
fn said(why: &str) -> String {
    let why = why.trim().trim_end_matches('.');
    if why.is_empty() { ".".to_owned() } else { format!(": {why}.") }
}

#[cfg(test)]
mod tests;
