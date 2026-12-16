//! The sidebar: tiles for whose mail it lists ([`Space`]), the views that span every account (All
//! Inboxes, Flagged, All Sent, All Mail), in the order the person drags them into, the
//! conversations they read last ([`recents`]), then each account's own mailboxes, folders nested
//! under their parents, closed out of sight where several accounts share the list until the person
//! opens them. Choosing one goes through [`SidebarHost::select_scope`]; what opening it means is
//! the host's decision. How the person arranged it is an [`Arrangement`], which the host keeps
//! between launches. Beside each account's name is a mark of where keeping it in step with its
//! server stands, when that is worth a look: being checked, out of reach, waiting for the person,
//! whom a password its servers turned down asks to give it again
//! ([`SidebarHost::update_password`]). Mail carried out of the list is let go on an account's
//! mailboxes to file it there ([`taking`]).

#![forbid(unsafe_code)]

mod arrangement;
mod recents;
mod spaces;
mod status;
mod taking;

use ore_core::sync::Status;
use ore_core::{Account, AccountId, Carried, MailStore, Mailbox, MailboxId, MailboxRole, MessageId, Scope};
use ore_ui::{Scheme, icons, space};
use rune::{El, Icon, Image, Transition, Tx, col, el, row, text};
use rune_kit::Kit;
use rune_kit::shell::{Sidebar, SidebarRow, SidebarSection};

use arrangement::View;
pub use arrangement::{Arrangement, Mailboxes};
pub use recents::{faces, recent_key};
pub use spaces::{Space, spaces};

/// How tall a row is: as compact as a browser's tabs down its side, on the 8 pt grid's half step.
const ROW: f32 = 3.5 * space::GRID;

/// What the sidebar needs from the app that embeds it.
pub trait SidebarHost: 'static {
    fn store(&self) -> &MailStore;
    /// What the list shows; none while there is no list to show it.
    fn selected_scope(&self) -> Option<Scope>;
    fn select_scope(&mut self, scope: Scope, tx: &mut Tx);
    fn arrangement(&self) -> &Arrangement;
    fn arrangement_mut(&mut self) -> &mut Arrangement;
    /// The person arranged the sidebar anew: keep the arrangement for the next launch.
    fn keep_arrangement(&mut self);
    /// Where keeping `account` in step with its server stands; None when it is kept here alone.
    fn sync_status(&self, account: AccountId) -> Option<Status>;
    /// Asks for `account`'s password again: its servers turned down the one Ore keeps.
    fn update_password(&mut self, account: AccountId);
    /// Whether the list counts conversations rather than messages, as it shows them: an unread
    /// count is then of the conversations with unread mail, as Gmail's.
    fn conversations(&self) -> bool;
    /// The mail the pointer carries out of the list, while it does.
    fn carried(&self) -> Option<Carried>;
    /// Whether letting go of `carried` on `mailbox` would file any of it anew.
    fn takes(&self, carried: &Carried, mailbox: MailboxId) -> bool;
    /// Files `carried`, let go on `mailbox`, there.
    fn file(&mut self, carried: &Carried, mailbox: MailboxId);
    /// The conversations read last, one message of each, the latest come to first.
    fn recents(&self) -> &[MessageId];
    /// Whether the conversation of `message` is open.
    fn is_reading(&self, message: MessageId) -> bool;
    fn open_recent(&mut self, message: MessageId);
    /// Takes the conversation of `message` out of those read last.
    fn forget_recent(&mut self, message: MessageId);
    /// The logo of who writes from `email`, once there is one.
    fn logo(&self, email: &str) -> Option<&Image>;
    /// Whether the person is in the calendar.
    fn shows_calendar(&self) -> bool;
    fn show_calendar(&mut self);
}

/// How much unread mail `scope` shows, as the list counts it: conversations or messages.
fn unread<H: SidebarHost>(host: &H, scope: Scope) -> usize {
    let store = host.store();
    if host.conversations() { store.unread_conversations(scope) } else { store.unread_count(scope) }
}

/// Has the sidebar follow the list beside it: when that comes to show another scope, by whatever
/// way the person went there, or comes to show at all, or accounts come and go, the sidebar turns
/// to the space that has a row for it, and the keyboard, if it was on a row of the space left, goes
/// to that. It stays as it is while those do: what the person closes there stays closed. True when
/// it turned.
pub fn follow<H: SidebarHost>(host: &mut H, tx: &mut Tx) -> bool {
    let accounts = host.store().accounts().len();
    let shown = host.selected_scope().map(|scope| (scope, accounts));
    let followed = std::mem::replace(&mut host.arrangement_mut().followed, shown);
    let Some((scope, _)) = shown.filter(|_| shown != followed) else { return false };
    let arrangement = host.arrangement();
    let Some(space) = arrangement.space_showing(host.store(), scope) else { return false };
    let on_a_row = tx.focus_within(&list_key(arrangement.space.within(host.store())));
    host.arrangement_mut().space = space;
    host.keep_arrangement();
    if on_a_row {
        tx.focus(row_key(scope), true);
    }
    true
}

/// The key of the rows of `space`.
fn list_key(space: Space) -> String {
    format!("{}-list", space.key())
}

/// The sidebar, `footer` at its foot under the mailboxes: what the app keeps there, as the Outbox.
pub fn view<H: SidebarHost>(host: &H, scheme: &Scheme, footer: Option<El>) -> El {
    let k = &scheme.kit;
    let store = host.store();
    let selected = host.selected_scope();
    let space = host.arrangement().space.within(store);
    let mut sidebar = Sidebar::new().label("Mailboxes").inset(0.0);
    if space == Space::All {
        sidebar = sidebar.section(views::<H>(host, selected, k));
    }
    let recents = recents::section(host, space, scheme);
    let accounts = store.accounts().iter().filter(|account| match space {
        Space::All => true,
        Space::Account(id) => account.id == id,
    });
    let accounts = accounts.map(|account| account_section::<H>(host, account, space, selected, k).build(k));
    // An account's own mailboxes lead its space, as the views across them lead everyone's.
    let sections: Vec<El> = match space {
        Space::All => recents.into_iter().chain(accounts).collect(),
        Space::Account(_) => accounts.chain(recents).collect(),
    };
    for section in sections {
        sidebar = sidebar.child(section);
    }
    if let Some(footer) = footer {
        sidebar = sidebar.footer(footer);
    }
    // Another space's list comes in whole, in the place of the last: none of its rows are the same.
    let list = el().key(list_key(space)).w_full().h_full().min_h(0.0).child(sidebar.build(k));
    let list = list.transition(Transition::opacity());
    let room = el().w_full().grow(1.0).min_h(0.0).child_exit(Transition::none()).child(list);
    col().w_full().h_full().min_h(0.0).gap(space::SM).child(spaces::spaces(host, scheme)).child(room)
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
fn views<H: SidebarHost>(host: &H, selected: Option<Scope>, k: &Kit) -> SidebarSection {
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

/// An account's mailboxes under its name, which closes them out of sight and opens them again
/// where it stands among others. Closed, it says how much unread mail waits in its inbox, and
/// opens by itself for mail the pointer carries that one of them would take.
fn account_section<H: SidebarHost>(
    host: &H,
    account: &Account,
    space: Space,
    selected: Option<Scope>,
    k: &Kit,
) -> SidebarSection {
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
    let mut section = SidebarSection::new(account.title()).key(format!("account-{}", id.0)).rows(rows);
    let mark = host.sync_status(id).and_then(|status| status::mark::<H>(account, &status, status_key(id), k));
    let mut waiting = None;
    if space == Space::All {
        let closed = host.arrangement().is_closed(store, id) && !takes_carried(host, id);
        waiting = closed.then(|| waiting_mail(host, id, k)).flatten();
        let other = if closed { Mailboxes::Open } else { Mailboxes::Closed };
        section = section.collapsed(closed).on_toggle(move |host: &mut H, _| {
            host.arrangement_mut().turn(id, other);
            host.keep_arrangement();
        });
    }
    if mark.is_some() || waiting.is_some() {
        section = section.action(row().gap(space::XS).center_y().children(mark).children(waiting));
    }
    section
}

/// Whether one of `account`'s mailboxes would take the mail the pointer carries.
fn takes_carried<H: SidebarHost>(host: &H, account: AccountId) -> bool {
    let Some(carried) = host.carried() else { return false };
    host.store().mailboxes_of(account).any(|mailbox| host.takes(&carried, mailbox.id))
}

/// How much unread mail waits in `account`'s inbox, as its row would say it; none for none.
fn waiting_mail<H: SidebarHost>(host: &H, account: AccountId, k: &Kit) -> Option<El> {
    let inbox = host.store().mailboxes_of(account).find(|mailbox| mailbox.role == MailboxRole::Inbox)?;
    let waiting = unread(host, Scope::Mailbox(inbox.id));
    (waiting > 0).then(|| count(waiting, k).key(waiting_key(account)).label(format!("{waiting} unread")))
}

/// Builds the key of the count of unread mail beside `account`'s name.
fn waiting_key(account: AccountId) -> String {
    format!("account-{}-unread", account.0)
}

/// `n` as the sidebar's rows count what they hold.
fn count(n: usize, k: &Kit) -> El {
    text(n.to_string()).font(k.ty.small).color(k.c.text_faint)
}

/// Builds the key the mark beside `account`'s name takes.
pub fn status_key(account: AccountId) -> String {
    format!("account-{}-status", account.0)
}

fn finish<H: SidebarHost>(row: SidebarRow, scope: Scope, count: usize, selected: Option<Scope>, k: &Kit) -> El {
    let mut row = row.selected(selected == Some(scope)).on_select(move |host: &mut H, tx| host.select_scope(scope, tx));
    if count > 0 {
        row = row.detail(count.to_string());
    }
    compact(row, k).key(row_key(scope))
}

/// `row` as the sidebar's rows are: as tall as [`ROW`], with the corners of its tiles.
fn compact(row: SidebarRow, k: &Kit) -> El {
    row.height(ROW).build(k).radius(k.radius.sm).continuous_corners()
}

/// The icon `scope` goes by, wherever the window names it.
pub fn scope_icon(store: &MailStore, scope: Scope) -> &'static Icon {
    match scope {
        Scope::AllInboxes => View::AllInboxes.icon(),
        Scope::Flagged => View::Flagged.icon(),
        Scope::Snoozed => View::Snoozed.icon(),
        Scope::AllSent => View::AllSent.icon(),
        Scope::AllMail => View::AllMail.icon(),
        Scope::Mailbox(id) => mailbox_icon(store.mailbox(id).map_or(MailboxRole::Custom, |mailbox| mailbox.role)),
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
