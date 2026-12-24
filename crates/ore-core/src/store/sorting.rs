//! The tabs of the Inbox ([`crate::category`]): which one each message shows under, how much in
//! each is unread, and the person sorting a sender into one. Sorting is an [`Action::Sort`] like
//! any change to mail, so ⌘Z takes it back; what it teaches is kept with the sender's account
//! ([`crate::Account::sorted`]) and holds for all their mail, what is here and what comes. No
//! server hears of it: the tabs are Ore's, on this computer.

use super::index::Listing;
use crate::{AccountEdit, AccountId, Action, Category, MailStore, Message, MessageId, Scope, Tabs, same_email};

/// A sender of an account an intent sorted into a tab, and where it was sorted before: none
/// while their mail showed as it came in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Resort {
    pub(super) account: AccountId,
    pub(super) email: String,
    pub(super) before: Option<Category>,
    pub(super) after: Category,
    /// The messages of theirs the intent named.
    pub(super) messages: Vec<MessageId>,
}

/// How much is unread under each tab of the Inbox: messages, or conversations while the list is
/// by conversation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TabCounts([usize; Category::ALL.len()]);

impl TabCounts {
    /// How much is unread under `category`'s tab.
    pub fn of(&self, category: Category) -> usize {
        self.0[category as usize]
    }
}

impl MailStore {
    /// The category `message` is sorted into: where the person sorted its sender, else what it
    /// came in as, or Primary in an account whose mail isn't sorted as it comes in
    /// ([`Provider::has_categories`](crate::Provider::has_categories)).
    pub fn category_of(&self, message: &Message) -> Category {
        let Some(account) = self.account(message.account) else { return message.category };
        let came_in = if account.provider.has_categories() { message.category } else { Category::Primary };
        account.sorts(&message.from.email).unwrap_or(came_in)
    }

    /// The tab of the Inbox `message` shows under while `tabs` are on: its category's, or
    /// Primary's when its category has none.
    pub fn tab_of(&self, message: &Message, tabs: Tabs) -> Category {
        tabs.tab_of(self.category_of(message))
    }

    /// Those of `listed` that show under `category`'s tab while `tabs` are on, in their order.
    pub fn in_tab(&self, listed: &[MessageId], category: Category, tabs: Tabs) -> Vec<MessageId> {
        let shows = |id: &&MessageId| self.message(**id).is_some_and(|m| self.tab_of(m, tabs) == category);
        listed.iter().filter(shows).copied().collect()
    }

    /// How much of what `scope` lists is unread under each tab while `tabs` are on: messages, or the
    /// conversations they are of when `conversations`, as Gmail counts them.
    pub fn unread_in_tabs(&self, scope: Scope, tabs: Tabs, conversations: bool) -> TabCounts {
        let mut counts = TabCounts::default();
        for conversation in self.listings(scope).flat_map(Listing::unread) {
            let under = conversation.iter().filter_map(|id| self.message(*id)).map(|m| self.tab_of(m, tabs) as usize);
            if conversations {
                let mut holds = TabCounts::default();
                under.for_each(|tab| holds.0[tab] = 1);
                counts.0.iter_mut().zip(holds.0).for_each(|(count, held)| *count += held);
            } else {
                under.for_each(|tab| counts.0[tab] += 1);
            }
        }
        counts
    }

    /// What `action` does to where the senders of `messages` are sorted: Sort sorts each into its
    /// category, once for each account and address, however many of their messages it names.
    pub(super) fn resorts(&self, action: &Action, messages: &[MessageId]) -> Vec<Resort> {
        let Action::Sort(after) = *action else { return Vec::new() };
        let mut resorts: Vec<Resort> = Vec::new();
        for message in messages.iter().filter_map(|id| self.message(*id)) {
            let email = message.from.email.trim();
            let known = resorts.iter_mut().find(|r| r.account == message.account && same_email(&r.email, email));
            if let Some(resort) = known {
                resort.messages.push(message.id);
                continue;
            }
            let before = self.account(message.account).and_then(|account| account.sorts(email));
            if before != Some(after) && !email.is_empty() {
                let (account, email) = (message.account, email.to_owned());
                resorts.push(Resort { account, email, before, after, messages: vec![message.id] });
            }
        }
        resorts
    }

    /// Sorts mail from `email` to `account` into `category`, or as it comes in (`None`).
    pub(super) fn set_sorted(&mut self, account: AccountId, email: &str, category: Option<Category>) {
        let Some(sorted) = self.account(account).map(|a| a.sorting(email, category)) else { return };
        // The account is there, found above: nothing else refuses an edit.
        self.edit_account(account, AccountEdit::Sorted(sorted)).ok();
    }
}

#[cfg(test)]
mod tests;
