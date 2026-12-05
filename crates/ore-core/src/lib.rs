//! Ore's headless mail domain. No UI, no GPU, no I/O: everything above it (features and the
//! desktop app) reads mail through [`MailStore`] and changes it only by applying a
//! [`MailIntent`], so the UI says *what* the person wants and the store decides *how*.

#![forbid(unsafe_code)]

pub mod fixture;
mod intent;
mod mailbox;
mod message;
mod store;

pub use intent::MailIntent;
pub use jiff::Timestamp;
pub use mailbox::{Mailbox, MailboxId, MailboxRole};
pub use message::{Address, Message, MessageId};
pub use store::{MailStore, StoreError};
