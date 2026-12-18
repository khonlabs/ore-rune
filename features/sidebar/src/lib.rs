//! The sidebar: the views that span every account (All Inboxes, Flagged, All Sent, All Mail), in
//! the order the person drags them into, then each account's own mailboxes, folders nested under
//! their parents, an account's closing out of sight when the person closes it. Choosing one goes
//! through [`SidebarHost::select_scope`]; what opening it means is the host's decision. How the
//! person arranged it is an [`Arrangement`], which the host keeps between launches. Beside each
//! account's name is a mark of where keeping it in step with its server stands, when that is
//! worth a look: being checked, out of reach, waiting for the person, whom a password its servers
//! turned down asks to give it again ([`SidebarHost::reconnect`]). Mail carried out of the
//! list is let go on an account's mailboxes to file it there ([`taking`]).

#![forbid(unsafe_code)]

mod arrangement;
mod status;
mod taking;

use ore_core::sync::Status;
use ore_core::{Account, AccountId, Carried, MailStore, Mailbox, MailboxId, MailboxRole, Scope};
use ore_ui::{Scheme, icons, space};
use rune::{El, Icon, Tx};
use rune_kit::Kit;
use rune_kit::shell::{Sidebar, SidebarRow, SidebarSection};

pub use arrangement::Arrangement;
use arrangement::View;

/// How tall a row is: a capsule easy to press, on the 8 pt grid.
const ROW: f32 = 4.0 * space::GRID;

/// What the sidebar needs from the app that embeds it.
pub trait SidebarHost: 'static {
    fn store(&self) -> &MailStore;
    fn selected_scope(&self) -> Scope;
    fn select_scope(&mut self, scope: Scope, tx: &mut Tx);
    fn arrangement(&self) -> &Arrangement;
    fn arrangement_mut(&mut self) -> &mut Arrangement;
    /// The person arranged the sidebar anew: keep the arrangement for the next launch.
    fn keep_arrangement(&mut self);
    /// Where keeping `account` in step with its server stands; None when it is kept here alone.
    fn sync_status(&self, account: AccountId) -> Option<Status>;
    /// Opens the way to sign `account` in again, whose servers no longer let Ore in: its password,
    /// or its service's page.
    fn reconnect(&mut self, account: AccountId);
    /// Whether the list counts conversations rather than messages, as it shows them: an unread
    /// count is then of the conversations with unread mail, as Gmail's.
    fn conversations(&self) -> bool;
    /// Whether letting go of `carried` on `mailbox` would file any of it anew.
    fn takes(&self, carried: &Carried, mailbox: MailboxId) -> bool;
    /// Files `carried`, let go on `mailbox`, there.
    fn file(&mut self, carried: &Carried, mailbox: MailboxId);
}

/// How much unread mail `scope` shows, as the list counts it: conversations or messages.
fn unread<H: SidebarHost>(host: &H, scope: Scope) -> usize {
    let store = host.store();
    if host.conversations() { store.unread_conversations(scope) } else { store.unread_count(scope) }
}

/// The sidebar, `footer` at its foot under the mailboxes: what the app keeps there, as the Outbox.
pub fn view<H: SidebarHost>(host: &H, scheme: &Scheme, footer: Option<El>) -> El {
    let k = &scheme.kit;
    let store = host.store();
    let selected = host.selected_scope();
    let mut sidebar = Sidebar::new().label("Mailboxes").section(views::<H>(host, selected, k));
    for account in store.accounts() {
        sidebar = sidebar.section(account_section::<H>(host, account, selected, k));
    }
    if let Some(footer) = footer {
        sidebar = sidebar.footer(footer);
    }
    sidebar.build(k)
}

/// Builds the key the sidebar gives `scope`'s row.
pub fn row_key(scope: Scope) -> String {
    match scope {
        Scope::AllInboxes => "scope-all-inboxes".to_owned(),
        Scope::Flagged => "scope-flagged".to_owned(),
        Scope::Snoozed => "scope-snoozed".to_owned(),
        Scope::AllSent => "scope-all-sent".to_owned(),
        Scope::AllMail => "scope-all-mail".to_owned(),
        Scope::Mailbox(id) => format!("mailbox-{}", id.0),
    }
}

/// The views across accounts, in the person's order, each dragged to a new place by its row. All
/// Inboxes counts its unread mail, and Flagged its flagged mail, which waits on the person; in
/// Snoozed, All Sent and All Mail a count would be noise.
fn views<H: SidebarHost>(host: &H, selected: Scope, k: &Kit) -> SidebarSection {
    let (store, arrangement) = (host.store(), host.arrangement());
    let shown = arrangement.shown(store);
    let rows = shown.iter().enumerate().map(|(at, &view)| {
        let scope = view.scope();
        let count = match view {
            View::AllInboxes => unread(host, scope),
            View::Flagged => arrangement.flagged(store),
            View::Snoozed | View::AllSent | View::AllMail => 0,
        };
        let moved = shown.clone();
        let row = SidebarRow::new(store.title(scope)).icon(view.icon()).reorder(
            &arrangement.drag,
            at,
            shown.len(),
            |host: &mut H| &mut host.arrangement_mut().drag,
            move |host: &mut H, from, to| {
                host.arrangement_mut().move_view(&moved, from, to);
                host.keep_arrangement();
            },
        );
        finish::<H>(row, scope, count, selected, k)
    });
    SidebarSection::new("Mailboxes").key("unified").rows(rows)
}

/// An account's mailboxes under its name, which closes them out of sight and opens them again.
fn account_section<H: SidebarHost>(host: &H, account: &Account, selected: Scope, k: &Kit) -> SidebarSection {
    let store = host.store();
    let id = account.id;
    let rows = store.mailboxes_of(id).map(|mailbox| {
        let scope = Scope::Mailbox(mailbox.id);
        let row = SidebarRow::new(mailbox.title())
            .icon(mailbox_icon(mailbox.role))
            .depth(u8::try_from(mailbox.depth()).unwrap_or(u8::MAX));
        let unread = if counts_unread(mailbox) { unread(host, scope) } else { 0 };
        let held = host.arrangement().is_held_over(mailbox.id);
        taking::target::<H>(finish::<H>(row, scope, unread, selected, k), mailbox.id, held, k)
    });
    let mut section = SidebarSection::new(account.title())
        .key(format!("account-{}", id.0))
        .collapsed(host.arrangement().is_closed(id))
        .on_toggle(move |host: &mut H, _| {
            host.arrangement_mut().toggle(id);
            host.keep_arrangement();
        })
        .rows(rows);
    if let Some(mark) = host.sync_status(id).and_then(|status| status::mark::<H>(account, &status, status_key(id), k)) {
        section = section.action(mark);
    }
    section
}

/// Builds the key the mark beside `account`'s name takes.
pub fn status_key(account: AccountId) -> String {
    format!("account-{}-status", account.0)
}

fn finish<H: SidebarHost>(row: SidebarRow, scope: Scope, count: usize, selected: Scope, k: &Kit) -> El {
    let mut row =
        row.height(ROW).selected(selected == scope).on_select(move |host: &mut H, tx| host.select_scope(scope, tx));
    if count > 0 {
        row = row.badge(count.to_string());
    }
    row.build(k).key(row_key(scope))
}

/// The icon `scope` goes by, here and wherever else the window names it.
pub fn scope_icon(store: &MailStore, scope: Scope) -> &'static Icon {
    match scope {
        Scope::AllInboxes => View::AllInboxes.icon(),
        Scope::Flagged => View::Flagged.icon(),
        Scope::Snoozed => View::Snoozed.icon(),
        Scope::AllSent => View::AllSent.icon(),
        Scope::AllMail => View::AllMail.icon(),
        Scope::Mailbox(id) => store.mailbox(id).map_or(&icons::FOLDER, |mailbox| mailbox_icon(mailbox.role)),
    }
}

/// Unread mail is news only where mail arrives: an inbox, a folder or label it is filed in. In
/// Sent, Drafts, Junk or Trash the count is noise.
fn counts_unread(mailbox: &Mailbox) -> bool {
    matches!(mailbox.role, MailboxRole::Inbox | MailboxRole::Important | MailboxRole::Custom)
}

fn mailbox_icon(role: MailboxRole) -> &'static Icon {
    match role {
        MailboxRole::Inbox => &icons::INBOX,
        MailboxRole::Flagged => &icons::FLAG,
        MailboxRole::Important => &icons::IMPORTANT,
        MailboxRole::Drafts => &icons::DRAFTS,
        MailboxRole::Sent => &icons::SENT,
        MailboxRole::Archive => &icons::ARCHIVE,
        MailboxRole::AllMail => &icons::ALL_MAIL,
        MailboxRole::Junk => &icons::JUNK,
        MailboxRole::Trash => &icons::TRASH,
        MailboxRole::Custom => &icons::FOLDER,
    }
}

#[cfg(test)]
mod tests;
