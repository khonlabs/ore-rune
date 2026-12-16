//! How the person arranged the sidebar: the order of the views across accounts, which they drag
//! into place, and the accounts whose mailboxes they closed. The host keeps it between launches,
//! in the plain terms [`Arrangement::order`] and [`Arrangement::closed`] give it, and gives it back
//! with [`Arrangement::restore`].

use std::collections::BTreeSet;

use ore_core::{AccountId, MailStore, MailboxId, Scope};
use ore_ui::icons;
use rune::{Icon, Selector};
use rune_kit::shell::{Reorder, ReorderLanding};

/// Points between a sidebar section's rows, as rune-kit lays them out: a dragged row's neighbours
/// step aside by their height and this.
const ROW_GAP: f32 = 2.0;

/// A view across every account, at the top of the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum View {
    AllInboxes,
    Flagged,
    Snoozed,
    AllSent,
    AllMail,
}

impl View {
    /// The standard order, the one mail clients share: inboxes first, flagged mail right after,
    /// then snoozed mail, as Gmail lists it, then sent mail, with All Mail last.
    const STANDARD: [View; 5] = [View::AllInboxes, View::Flagged, View::Snoozed, View::AllSent, View::AllMail];

    pub(crate) fn scope(self) -> Scope {
        match self {
            Self::AllInboxes => Scope::AllInboxes,
            Self::Flagged => Scope::Flagged,
            Self::Snoozed => Scope::Snoozed,
            Self::AllSent => Scope::AllSent,
            Self::AllMail => Scope::AllMail,
        }
    }

    pub(crate) fn icon(self) -> &'static Icon {
        match self {
            Self::AllInboxes => &icons::INBOX,
            Self::Flagged => &icons::FLAG,
            Self::Snoozed => &icons::CLOCK,
            Self::AllSent => &icons::SENT,
            Self::AllMail => &icons::ALL_MAIL,
        }
    }

    /// The name it is kept under. Never changed: an arrangement an earlier Ore kept reads by it.
    fn name(self) -> &'static str {
        match self {
            Self::AllInboxes => "all-inboxes",
            Self::Flagged => "flagged",
            Self::Snoozed => "snoozed",
            Self::AllSent => "all-sent",
            Self::AllMail => "all-mail",
        }
    }
}

/// The sidebar's arrangement, and a view being dragged to its new place.
pub struct Arrangement {
    /// Every view in the person's order, those hidden for now among them (All Sent, with one
    /// account), so an order outlives accounts coming and going.
    order: [View; 5],
    /// The accounts whose mailboxes are out of sight.
    closed: BTreeSet<AccountId>,
    /// A view being dragged.
    pub(crate) drag: Reorder,
    /// The mailbox mail carried out of the list is held over, which takes it.
    held_over: Option<MailboxId>,
    /// How many messages are flagged, worked out once for each revision of the store.
    flagged: Selector<usize>,
}

impl Default for Arrangement {
    fn default() -> Self {
        Self::restore(&[], [])
    }
}

impl Arrangement {
    /// The arrangement the host kept: `order`, the names of the views across accounts as
    /// [`Arrangement::order`] gave them, and `closed`, the accounts closed. It never fails: names
    /// it doesn't know, or knows already, are passed over, and the views `order` leaves out follow
    /// in their standard order.
    pub fn restore(order: &[String], closed: impl IntoIterator<Item = AccountId>) -> Self {
        let named = order.iter().filter_map(|name| View::STANDARD.into_iter().find(|view| view.name() == name));
        let mut views = Vec::with_capacity(View::STANDARD.len());
        for view in named.chain(View::STANDARD) {
            if !views.contains(&view) {
                views.push(view);
            }
        }
        Self {
            order: views.try_into().unwrap_or(View::STANDARD),
            closed: closed.into_iter().collect(),
            drag: Reorder::new().gap(ROW_GAP).landing(ReorderLanding::HalfRow),
            held_over: None,
            flagged: Selector::new(),
        }
    }

    /// The views across accounts, by name, in the person's order: what the host keeps.
    pub fn order(&self) -> Vec<&'static str> {
        self.order.into_iter().map(View::name).collect()
    }

    /// The accounts closed: what the host keeps.
    pub fn closed(&self) -> impl Iterator<Item = AccountId> + '_ {
        self.closed.iter().copied()
    }

    /// Whether `account`'s mailboxes are out of sight.
    pub fn is_closed(&self, account: AccountId) -> bool {
        self.closed.contains(&account)
    }

    /// The views the sidebar shows, in the person's order: All Sent only means something across
    /// two accounts or more.
    pub(crate) fn shown(&self, store: &MailStore) -> Vec<View> {
        let several = store.accounts().len() > 1;
        self.order.into_iter().filter(|&view| view != View::AllSent || several).collect()
    }

    /// Moves the view at `from` among `shown`, the views the sidebar shows, to `to` among them, as
    /// a drag lands it; those hidden keep their places among the rest.
    pub(crate) fn move_view(&mut self, shown: &[View], from: usize, to: usize) {
        let Some(&moving) = shown.get(from) else { return };
        let mut order: Vec<View> = self.order.into_iter().filter(|&view| view != moving).collect();
        // It lands before the view shown after it once moved, else at the very end.
        let next = shown.iter().filter(|&&view| view != moving).nth(to);
        let at = next.and_then(|next| order.iter().position(|view| view == next)).unwrap_or(order.len());
        order.insert(at, moving);
        if let Ok(order) = order.try_into() {
            self.order = order;
        }
    }

    /// Closes `account`'s mailboxes, or opens them again.
    pub(crate) fn toggle(&mut self, account: AccountId) {
        if !self.closed.remove(&account) {
            self.closed.insert(account);
        }
    }

    /// Mail the pointer carries is held over `mailbox`, which takes it.
    pub fn hold_over(&mut self, mailbox: MailboxId) {
        self.held_over = Some(mailbox);
    }

    /// Mail is no longer held over `mailbox`: let go, carried on or put back.
    pub(crate) fn leave(&mut self, mailbox: MailboxId) {
        if self.is_held_over(mailbox) {
            self.held_over = None;
        }
    }

    /// Whether mail is held over `mailbox`, which takes it.
    pub(crate) fn is_held_over(&self, mailbox: MailboxId) -> bool {
        self.held_over == Some(mailbox)
    }

    /// The mailbox mail is held over, which takes it.
    #[cfg(test)]
    pub(crate) fn held_over(&self) -> Option<MailboxId> {
        self.held_over
    }

    /// Forgets `account`, which is gone. True when the arrangement changed: it was closed.
    pub fn forget(&mut self, account: AccountId) -> bool {
        self.closed.remove(&account)
    }

    /// How many messages are flagged across accounts, outside Trash and Junk.
    pub(crate) fn flagged(&self, store: &MailStore) -> usize {
        *self.flagged.get_or_compute(store.revision(), || store.messages_in(Scope::Flagged).len())
    }
}

#[cfg(test)]
mod tests;
