//! A chat with the assistant as it is kept from one run to the next ([`KeptChat`]): the mail it
//! reads, the numbers its messages are cited by, and what was asked and answered in it. A chat
//! nothing was answered in is never kept.
//!
//! The chat beside the mail says what to keep and what to forget as its chats change
//! ([`ChatChange`]); the app keeps them beside the mail, and hands them back when it next opens.

use ore_core::{AccountId, Timestamp};

use crate::{Numbers, Source};

/// A chat as it is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptChat {
    /// The chat's number, its own for as long as it is kept.
    pub id: u64,
    /// The mail it is about; none for a chat begun with no message chosen.
    pub about: Option<Source>,
    /// Mail the person had it read besides, in the order they added it.
    pub added: Vec<Source>,
    /// The numbers its answers cite messages by.
    pub numbers: Numbers,
    /// The accounts whose mail it read. An answer may say what that mail says, so the chat is
    /// forgotten with any of them.
    pub accounts: Vec<AccountId>,
    /// What was asked and answered, oldest first.
    pub exchanges: Vec<KeptExchange>,
}

/// A question and the model's answer to it, as they are kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptExchange {
    pub question: String,
    /// The answer as the model wrote it.
    pub answer: String,
    /// How many messages the model wasn't given, the mail being more than it reads at once.
    pub left_out: usize,
    /// When the answer came.
    pub at: Timestamp,
}

impl KeptChat {
    /// When the last answer came: when the person was last asking in it. None in a chat nothing
    /// was answered in.
    pub fn used(&self) -> Option<Timestamp> {
        self.exchanges.last().map(|exchange| exchange.at)
    }
}

/// What becomes of a kept chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatChange {
    /// Keep the chat as it now is, in place of what was kept under its number.
    Keep(KeptChat),
    /// Forget the chat kept under this number.
    Forget(u64),
}
