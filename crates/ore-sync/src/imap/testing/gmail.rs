//! What makes a [`TestServer`] Gmail's: labels on messages, read and changed (X-GM-LABELS), Gmail's
//! ids for messages and conversations (X-GM-MSGID, X-GM-THRID), and the folders that show All
//! Mail's messages under a label, where what is moved or filed goes to All Mail under that label.
//! Gmail's search words (X-GM-RAW) are read as words the message holds, each one: enough for the
//! session's tests, not Gmail's whole search.

use ore_core::RemoteRef;

use super::super::GmailImapSession;
use super::{Message, State, TestDial, TestServer, keeping, named};

/// Gmail's folders that hold mail, and the UIDVALIDITY each has.
pub(crate) const ALL_MAIL: &str = "[Gmail]/All Mail";
pub(crate) const TRASH: &str = "[Gmail]/Trash";
pub(crate) const SPAM: &str = "[Gmail]/Spam";
pub(crate) const ALL_MAIL_VALIDITY: u32 = 11;
pub(crate) const SPAM_VALIDITY: u32 = 12;
pub(crate) const TRASH_VALIDITY: u32 = 13;

/// The name of message `uid` of All Mail.
pub(crate) fn in_all_mail(uid: u32) -> RemoteRef {
    named(ALL_MAIL, ALL_MAIL_VALIDITY, uid)
}

/// The name of message `uid` of Trash.
pub(crate) fn in_trash(uid: u32) -> RemoteRef {
    named(TRASH, TRASH_VALIDITY, uid)
}

/// The name of message `uid` of Spam.
pub(crate) fn in_spam(uid: u32) -> RemoteRef {
    named(SPAM, SPAM_VALIDITY, uid)
}

impl TestServer {
    /// A Gmail session with it, signed in with the password the account keeps.
    pub(crate) fn gmail_session(&self) -> GmailImapSession<TestDial> {
        GmailImapSession::new(self.dial(keeping(Some(super::PASSWORD))))
    }

    /// Makes the person's label `name` list as a folder of its own.
    pub(crate) fn add_label(&self, name: &str) {
        self.lock().mailboxes.push(super::Mailbox::new(name, vec!["\\HasNoChildren"], 0, Some(name)));
    }

    /// Renames the person's label `name` to `to`, on every message under it: as Gmail does, none of
    /// them said to have changed.
    pub(crate) fn rename_label(&self, name: &str, to: &str) {
        let mut state = self.lock();
        for mailbox in &mut state.mailboxes {
            if mailbox.view.as_deref() == Some(name) {
                (mailbox.name, mailbox.view) = (to.to_owned(), Some(to.to_owned()));
            }
            let labels = mailbox.messages.values_mut().flat_map(|message| &mut message.labels);
            labels.filter(|label| *label == name).for_each(|label| *label = to.to_owned());
        }
    }

    /// Files `source` in `mailbox` (All Mail, Trash or Spam) flagged `flags` and labelled `labels`,
    /// as mail arriving or filed elsewhere: its UID.
    pub(crate) fn deliver_labelled(&self, mailbox: &str, source: &str, flags: &[&str], labels: &[&str]) -> u32 {
        let mut state = self.lock();
        let uid = state.deliver(mailbox, source, flags);
        let message = state.message_mut(mailbox, uid);
        message.labels = labels.iter().map(|label| (*label).to_owned()).collect();
        uid
    }

    /// The labels on message `uid` of `mailbox`.
    pub(crate) fn labels(&self, mailbox: &str, uid: u32) -> Vec<String> {
        let state = self.lock();
        state.mailbox(mailbox).and_then(|held| held.messages.get(&uid)).map(|m| m.labels.clone()).unwrap_or_default()
    }

    /// Gives message `uid` of `mailbox` these labels, as another device does.
    pub(crate) fn set_labels(&self, mailbox: &str, uid: u32, labels: &[&str]) {
        self.lock().set_labels(mailbox, uid, labels);
    }

    /// Puts message `uid` of `mailbox` in the conversation of message `with` of `mailbox`.
    pub(crate) fn join_thread(&self, mailbox: &str, uid: u32, with: u32) {
        let mut state = self.lock();
        let thread = state.message_mut(mailbox, with).thread;
        state.message_mut(mailbox, uid).thread = thread;
    }

    /// Gmail's id for its conversation with message `uid` of `mailbox`.
    pub(crate) fn thread(&self, mailbox: &str, uid: u32) -> u64 {
        self.lock().message_mut(mailbox, uid).thread
    }

    /// Stops listing the folder `name`, as Gmail does one the person hid from IMAP.
    pub(crate) fn hide(&self, name: &str) {
        self.lock().mailboxes.retain(|mailbox| mailbox.name != name);
    }
}

impl State {
    pub(super) fn set_labels(&mut self, mailbox: &str, uid: u32, labels: &[&str]) {
        let modseq = self.next_modseq();
        let message = self.message_mut(mailbox, uid);
        message.labels = labels.iter().map(|label| (*label).to_owned()).collect();
        message.modseq = modseq;
        self.mailbox_mut(mailbox).expect("a mailbox the server has").highest_modseq = modseq;
    }

    /// The mailbox what is filed in the one named `name` is held in, and the label it is filed
    /// under there: a label's folder files in All Mail.
    pub(super) fn filed_in(&self, name: &str) -> Option<(String, Option<String>)> {
        let mailbox = self.mailbox(name)?;
        Some(match &mailbox.view {
            Some(label) => (ALL_MAIL.to_owned(), Some(label.clone())),
            None => (mailbox.name.clone(), None),
        })
    }
}

/// The labels on `message` as a FETCH gives them: Gmail's own as atoms, the person's as strings.
pub(super) fn labels_item(message: &Message) -> String {
    let labels: Vec<String> = message
        .labels
        .iter()
        .map(|label| if label.starts_with('\\') { label.clone() } else { super::structure::quoted(label) })
        .collect();
    format!("X-GM-LABELS ({})", labels.join(" "))
}

/// Puts `labels` on `message`, or takes them off.
pub(super) fn store_labels(message: &mut Message, labels: &[String], adding: bool) {
    for label in labels {
        message.labels.retain(|kept| !kept.eq_ignore_ascii_case(label));
        if adding {
            message.labels.push(label.clone());
        }
    }
}

/// Whether `message` holds every word of `query`, Gmail's search words, an operator's name and
/// quotes left out.
pub(super) fn holds_words(message: &Message, query: &str) -> bool {
    let text = String::from_utf8_lossy(&message.source).to_lowercase();
    query
        .split_whitespace()
        .map(|word| word.rsplit(':').next().unwrap_or(word).trim_matches(['"', '{', '}']).to_lowercase())
        .filter(|word| !word.is_empty())
        .all(|word| text.contains(&word))
}
