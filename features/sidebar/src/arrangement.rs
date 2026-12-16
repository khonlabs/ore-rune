//! How the person arranged the sidebar: the order of the views across accounts, which they drag
//! into place, the accounts whose mailboxes they closed or opened, and whose mail it lists
//! ([`Space`]). The host keeps it between launches, in the plain terms [`Arrangement::order`],
//! [`Arrangement::turned`] and [`Arrangement::space`] give it, and gives it back with
//! [`Arrangement::restore`].

use std::collections::BTreeMap;

use ore_core::{AccountId, MailStore, MailboxId, MailboxRole, Message, Scope};
use ore_ui::icons;
use rune::{Icon, Selector};
use rune_kit::shell::{Reorder, ReorderLanding};

use crate::Space;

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

/// How an account's mailboxes stand among the other accounts', in the space they share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mailboxes {
    Open,
    Closed,
}

/// The sidebar's arrangement, and a view being dragged to its new place.
pub struct Arrangement {
    /// Every view in the person's order, those hidden for now among them (All Sent, with one
    /// account), so an order outlives accounts coming and going.
    order: [View; 5],
    /// The accounts whose mailboxes the person closed out of sight among the others', and those
    /// they opened there. The rest are as they start ([`Arrangement::is_closed`]).
    turned: BTreeMap<AccountId, Mailboxes>,
    /// Whose mail the sidebar lists.
    pub(crate) space: Space,
    /// What the list showed as the sidebar last looked ([`follow`](crate::follow)), and how many
    /// accounts there were, as that says which rows there are; none while there was no list.
    pub(crate) followed: Option<(Scope, usize)>,
    /// A view being dragged.
    pub(crate) drag: Reorder,
    /// The mailbox mail carried out of the list is held over, which takes it.
    held_over: Option<MailboxId>,
    /// How many messages are flagged, worked out once for each revision of the store.
    flagged: Selector<usize>,
}

impl Default for Arrangement {
    fn default() -> Self {
        Self::restore(&[], [], Space::All)
    }
}

impl Arrangement {
    /// The arrangement the host kept: `order`, the names of the views across accounts as
    /// [`Arrangement::order`] gave them, `turned`, the accounts closed or opened, and `space`. It
    /// never fails: names it doesn't know, or knows already, are passed over, and the views `order`
    /// leaves out follow in their standard order.
    pub fn restore(order: &[String], turned: impl IntoIterator<Item = (AccountId, Mailboxes)>, space: Space) -> Self {
        let named = order.iter().filter_map(|name| View::STANDARD.into_iter().find(|view| view.name() == name));
        let mut views = Vec::with_capacity(View::STANDARD.len());
        for view in named.chain(View::STANDARD) {
            if !views.contains(&view) {
                views.push(view);
            }
        }
        Self {
            order: views.try_into().unwrap_or(View::STANDARD),
            turned: turned.into_iter().collect(),
            space,
            followed: None,
            drag: Reorder::new().gap(ROW_GAP).landing(ReorderLanding::HalfRow),
            held_over: None,
            flagged: Selector::new(),
        }
    }

    /// The views across accounts, by name, in the person's order: what the host keeps.
    pub fn order(&self) -> Vec<&'static str> {
        self.order.into_iter().map(View::name).collect()
    }

    /// The accounts the person closed or opened: what the host keeps.
    pub fn turned(&self) -> impl Iterator<Item = (AccountId, Mailboxes)> + '_ {
        self.turned.iter().map(|(&account, &stand)| (account, stand))
    }

    /// Whose mail the sidebar lists: what the host keeps.
    pub fn space(&self) -> Space {
        self.space
    }

    /// Whether a row for `scope` shows, scrolled to or not: the accounts' space has none for the
    /// mailboxes of an account closed there.
    fn shows(&self, store: &MailStore, scope: Scope) -> bool {
        let space = self.space.within(store);
        let closed = || account_of(store, scope).is_some_and(|account| self.is_closed(store, account));
        space.lists(store, scope) && !(space == Space::All && closed())
    }

    /// The space to turn to for a row for `scope` to show: an account's own for a mailbox of its,
    /// else the one they share. None where one shows already.
    pub(crate) fn space_showing(&self, store: &MailStore, scope: Scope) -> Option<Space> {
        let turned = || account_of(store, scope).map_or(Space::All, Space::Account).within(store);
        (!self.shows(store, scope)).then(turned)
    }

    /// Where to go for `message`, staying in the space the sidebar is in where that lists it: the
    /// inbox it waits in (its account's own in that account's space, else every inbox), else a
    /// mailbox it is filed in that shows, else All Mail. Mail thrown away is in none of the views
    /// across accounts, only in the mailbox it was thrown in.
    pub fn scope_of(&self, store: &MailStore, message: &Message) -> Scope {
        let is_inbox = |id: &MailboxId| store.mailbox(*id).is_some_and(|mailbox| mailbox.role == MailboxRole::Inbox);
        if message.mailboxes.iter().any(is_inbox) {
            let own = Space::Account(message.account);
            return if self.space.within(store) == own { own.inbox(store) } else { Scope::AllInboxes };
        }
        let filed = message.mailboxes.iter().filter_map(|&mailbox| store.mailbox(mailbox));
        // Thrown away, it keeps its labels but is listed under none of them.
        if let Some(thrown) = filed.clone().find(|mailbox| mailbox.role.is_discarded()) {
            return Scope::Mailbox(thrown.id);
        }
        // Its account's own All Mail lists it too, as labels file archived mail in nothing else.
        let kept = store.mailboxes_of(message.account).filter(|mailbox| mailbox.role == MailboxRole::AllMail);
        let mut lists = filed.chain(kept).map(|mailbox| Scope::Mailbox(mailbox.id));
        lists.find(|&scope| self.shows(store, scope)).unwrap_or(Scope::AllMail)
    }

    /// Whether `account`'s mailboxes are out of sight in the space the accounts share: from the
    /// start where there are several, as each has a space of its own, one press away.
    pub fn is_closed(&self, store: &MailStore, account: AccountId) -> bool {
        let start = if store.accounts().len() > 1 { Mailboxes::Closed } else { Mailboxes::Open };
        *self.turned.get(&account).unwrap_or(&start) == Mailboxes::Closed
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

    /// Closes `account`'s mailboxes, or opens them.
    pub(crate) fn turn(&mut self, account: AccountId, to: Mailboxes) {
        self.turned.insert(account, to);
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

    /// Forgets `account`, gone from `store`, and leaves a space that went with it: its own, or the
    /// one account's there is now. True when the arrangement changed: the person had closed or
    /// opened the account, or was in such a space.
    pub fn forget(&mut self, store: &MailStore, account: AccountId) -> bool {
        let space = self.space.within(store);
        let left = std::mem::replace(&mut self.space, space) != space;
        self.turned.remove(&account).is_some() || left
    }

    /// How many messages are flagged across accounts, outside Trash and Junk.
    pub(crate) fn flagged(&self, store: &MailStore) -> usize {
        *self.flagged.get_or_compute(store.revision(), || store.messages_in(Scope::Flagged).len())
    }
}

/// The account `scope` is a mailbox of; none for what spans them.
fn account_of(store: &MailStore, scope: Scope) -> Option<AccountId> {
    let Scope::Mailbox(mailbox) = scope else { return None };
    store.mailbox(mailbox).map(|mailbox| mailbox.account)
}

#[cfg(test)]
mod tests;
