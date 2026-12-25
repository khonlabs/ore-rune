//! What Ore's notifications of new mail say, and the names they are posted under: a message's its
//! own (`mail.<id>`), so telling of it again replaces it, and one summary per account
//! (`summary.<id>`), so another burst there replaces the last.

use ore_core::new_mail::{Announcement, NewMail, Notice, Summary};
use ore_core::{AccountId, MailStore, MessageId, display_subject};
use rune_notify::Notification;

/// What the person can do to a message from its notification. Only Reply brings Ore forward; the
/// rest are done where Ore is, as the window would do them, Undo and all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Read,
    Archive,
    Trash,
    Reply,
}

impl Act {
    /// Every one, in the order a notification offers them.
    const ALL: [Act; 4] = [Act::Read, Act::Archive, Act::Trash, Act::Reply];

    /// The id its button comes back with.
    fn id(self) -> &'static str {
        match self {
            Act::Read => "read",
            Act::Archive => "archive",
            Act::Trash => "trash",
            Act::Reply => "reply",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Act::Read => "Mark as Read",
            Act::Archive => "Archive",
            Act::Trash => "Move to Trash",
            Act::Reply => "Reply",
        }
    }

    /// The one whose button comes back as `id`.
    pub(crate) fn of(id: &str) -> Option<Act> {
        Act::ALL.into_iter().find(|act| act.id() == id)
    }
}

const MESSAGE: &str = "mail.";
const SUMMARY: &str = "summary.";

/// The name what tells of the messages that can't be sent is posted under: one for all of them.
pub(crate) const UNSENT: &str = "unsent";

/// What tells of the messages that can't be sent, as `said`.
pub(crate) fn unsent(said: &str) -> Notification {
    Notification::new(UNSENT, "Mail Not Sent").body(said).sound(true)
}

/// The name `notice` is posted under.
pub(crate) fn name(notice: Notice) -> String {
    match notice {
        Notice::Message(message) => format!("{MESSAGE}{}", message.0),
        Notice::Summary(account) => format!("{SUMMARY}{}", account.0),
    }
}

/// The notice posted under `name`; None for a name Ore never posts under.
pub(crate) fn notice(name: &str) -> Option<Notice> {
    if let Some(id) = name.strip_prefix(MESSAGE) {
        return id.parse().ok().map(|id| Notice::Message(MessageId(id)));
    }
    name.strip_prefix(SUMMARY)?.parse().ok().map(|id| Notice::Summary(AccountId(id)))
}

/// The notifications `announcement` makes: one for each message, or one for the burst.
pub(crate) fn notifications(store: &MailStore, announcement: &Announcement) -> Vec<Notification> {
    match announcement {
        Announcement::Each(mail) => mail.iter().map(message).collect(),
        Announcement::Summary(summary) => {
            let title = store.account(summary.account).map_or("", |account| account.title());
            vec![burst(summary, title)]
        }
    }
}

/// The sender as the title; the subject, then the start of the message, below it.
fn message(mail: &NewMail) -> Notification {
    let subject = display_subject(&mail.subject);
    let preview = mail.preview.trim();
    let body = if preview.is_empty() { subject.to_owned() } else { format!("{subject}\n{preview}") };
    let notification = Notification::new(name(Notice::Message(mail.message)), &mail.sender).body(body).sound(true);
    Act::ALL.into_iter().fold(notification, |notification, act| notification.action(act.id(), act.label()))
}

/// "12 New Messages", from the account titled `account`, naming a few of the senders. It offers
/// no buttons: they would be for one message, and this is for many.
fn burst(summary: &Summary, account: &str) -> Notification {
    let title = format!("{} New Messages", summary.count);
    let body = if account.is_empty() { senders(summary) } else { format!("{account}\n{}", senders(summary)) };
    Notification::new(name(Notice::Summary(summary.account)), title).body(body).sound(true)
}

/// "Ana, Ben and Cat", or "Ana, Ben, Cat and 2 more" when others wrote too.
pub(crate) fn senders(summary: &Summary) -> String {
    let names = summary.senders.as_slice();
    let others = summary.sender_count.saturating_sub(names.len());
    if others > 0 {
        return format!("{} and {others} more", names.join(", "));
    }
    match names {
        [] => String::new(),
        [only] => only.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests;
