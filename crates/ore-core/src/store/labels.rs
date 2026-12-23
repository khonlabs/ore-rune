//! The labels the person made, as Gmail has them: what Label as… lists and ticks, and the chips a row
//! shows. A conversation wears a label while any message of it does. Mail that lives in folders has
//! none: where it is filed is one place.

use crate::{AccountId, Labeled, MailStore, Mailbox, MailboxRole, Message, Organization};

impl MailStore {
    /// The labels the person made that `conversations`, each what one row shows whole, can wear, in
    /// sidebar order, each with how many of their messages wear it. Every one does once all that take a
    /// label put on it do ([`reach`](Self::reach)): a draft that doesn't holds nothing back. None when
    /// they are of more than one account, or of an account whose mail lives in folders.
    pub fn labels_for<'a>(&'a self, conversations: &[Vec<&Message>]) -> Vec<(&'a Mailbox, Labeled)> {
        let messages = || conversations.iter().flatten().copied();
        let Some(first) = messages().next().filter(|message| self.wears_labels(message)) else { return Vec::new() };
        if messages().any(|message| message.account != first.account) {
            return Vec::new();
        }
        let takes: Vec<&Message> = conversations.iter().flat_map(|messages| self.but_drafts(messages)).collect();
        self.labels(first.account)
            .map(|label| {
                let wears = |message: &Message| message.mailboxes.contains(&label.id);
                let labeled = if takes.iter().all(|message| wears(message)) {
                    Labeled::Every
                } else if messages().any(wears) {
                    Labeled::Some
                } else {
                    Labeled::No
                };
                (label, labeled)
            })
            .collect()
    }

    /// The labels the person made that any of `messages`, of one account, wears, in sidebar order: none
    /// for mail that lives in folders, where where it is filed is where the list shows it.
    pub fn labels_of(&self, messages: &[&Message]) -> Vec<&Mailbox> {
        let Some(first) = messages.first().filter(|message| self.wears_labels(message)) else { return Vec::new() };
        let worn = |label: &&Mailbox| messages.iter().any(|message| message.mailboxes.contains(&label.id));
        self.labels(first.account).filter(worn).collect()
    }

    /// The labels, or folders, the person made in `account`, in sidebar order.
    fn labels(&self, account: AccountId) -> impl Iterator<Item = &Mailbox> {
        self.mailboxes_of(account).filter(|mailbox| mailbox.role == MailboxRole::Custom)
    }

    /// Whether `message` lives under labels, rather than in a folder.
    pub(super) fn wears_labels(&self, message: &Message) -> bool {
        self.account(message.account).is_some_and(|account| account.organization == Organization::Labels)
    }
}

#[cfg(test)]
mod tests;
