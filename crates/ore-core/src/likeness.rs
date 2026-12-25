//! What a message is known again by under another name. What may change while it stays itself is left
//! out: its filing, flags and preview, and its size, which one server says and another doesn't. So are
//! its files, which are what Ore made of what it was told, and whom it went to unseen, which a server that
//! keeps what it sends as it was delivered doesn't say.

use jiff::Timestamp;

use crate::{Address, DraftId, Flags, Header, Message, normalize_message_id};

/// What a message says that is no other's, and stays the same wherever its server files it and
/// whatever it calls it there: when it came, whom it is from and to, what about, and what it goes by and
/// answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Likeness(String);

impl Likeness {
    /// One kept before, as [`as_str`](Self::as_str) gave it.
    pub fn new(kept: impl Into<String>) -> Self {
        Self(kept.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn of(message: &Message) -> Self {
        Self::written(
            &message.from,
            [&message.to, &message.cc, unseen(&message.bcc, message.flags), &message.reply_to],
            &message.subject,
            message.received,
            [&message.message_id, &message.in_reply_to].map(|id| id.as_deref()),
            &mut message.references.iter().map(|id| &**id),
            message.thread_hint.as_deref(),
        )
    }

    /// That of the copy of a draft written here: its server's copies of it say its id, whatever became of
    /// its words since.
    pub(crate) fn of_draft(draft: &DraftId) -> Self {
        Self(format!("draft {}", draft.as_str()))
    }

    /// That of the message `header` describes, the same as [`of`](Self::of) it once it is here.
    pub(crate) fn of_header(header: &Header) -> Self {
        Self::written(
            &header.from,
            [&header.to, &header.cc, unseen(&header.bcc, header.flags), &header.reply_to],
            &header.subject,
            header.received,
            [&header.message_id, &header.in_reply_to].map(|id| id.as_deref()),
            &mut header.references.iter().map(String::as_str),
            header.thread_hint.as_deref(),
        )
    }

    fn written(
        from: &Address,
        lists: [&[Address]; 4],
        subject: &str,
        received: Timestamp,
        ids: [Option<&str>; 2],
        references: &mut dyn Iterator<Item = &str>,
        thread_hint: Option<&str>,
    ) -> Self {
        let address = |address: &Address| format!("{} <{}>", address.name, address.email);
        let mut lines = vec![received.to_string(), address(from), subject.to_owned()];
        lines.extend(lists.map(|list| list.iter().map(address).collect::<Vec<_>>().join(", ")));
        lines.extend(ids.map(|id| id.map(normalize_message_id).unwrap_or_default()));
        lines.push(references.map(normalize_message_id).collect::<Vec<_>>().join(" "));
        lines.extend(thread_hint.map(str::to_owned));
        Self(lines.join("\n"))
    }
}

/// `bcc`, of a message with `flags`, where it tells it from others: a draft names everyone it is to go to.
fn unseen(bcc: &[Address], flags: Flags) -> &[Address] {
    if flags.contains(Flags::DRAFT) { bcc } else { &[] }
}

#[cfg(test)]
mod tests;
