//! The sidebar: the views that span every account (All Inboxes, Flagged, All Sent, All Mail),
//! then each account's own mailboxes, folders nested under their parents. Choosing one goes
//! through [`SidebarHost::select_scope`]; what opening it means is the host's decision.

#![forbid(unsafe_code)]

use ore_core::{Account, MailStore, Mailbox, MailboxRole, Scope};
use ore_ui::{Scheme, icons};
use rune::{El, Icon, Tx};
use rune_kit::Kit;
use rune_kit::shell::{Sidebar, SidebarRow, SidebarSection};

/// What the sidebar needs from the app that embeds it.
pub trait SidebarHost: 'static {
    fn store(&self) -> &MailStore;
    fn selected_scope(&self) -> Scope;
    fn select_scope(&mut self, scope: Scope, tx: &mut Tx);
}

/// The views across accounts, in the order they are listed, with their icons.
const UNIFIED: [(Scope, &Icon); 4] = [
    (Scope::AllInboxes, &icons::INBOX),
    (Scope::Flagged, &icons::FLAG),
    (Scope::AllSent, &icons::SENT),
    (Scope::AllMail, &icons::ALL_MAIL),
];

/// The sidebar, `footer` at its foot under the mailboxes: what the app keeps there, as the Outbox.
pub fn view<H: SidebarHost>(host: &H, scheme: &Scheme, footer: Option<El>) -> El {
    let k = &scheme.kit;
    let store = host.store();
    let selected = host.selected_scope();
    let unified = UNIFIED.iter().map(|&(scope, icon)| {
        let row = SidebarRow::new(store.title(scope)).icon(icon);
        let unread = if scope == Scope::AllInboxes { store.unread_count(scope) } else { 0 };
        finish::<H>(row, scope, unread, selected, k)
    });
    let mut sidebar =
        Sidebar::new().label("Mailboxes").section(SidebarSection::new("Mailboxes").key("unified").rows(unified));
    for account in store.accounts() {
        sidebar = sidebar.section(account_section::<H>(store, account, selected, k));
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
        Scope::AllSent => "scope-all-sent".to_owned(),
        Scope::AllMail => "scope-all-mail".to_owned(),
        Scope::Mailbox(id) => format!("mailbox-{}", id.0),
    }
}

fn account_section<H: SidebarHost>(store: &MailStore, account: &Account, selected: Scope, k: &Kit) -> SidebarSection {
    let rows = store.mailboxes_of(account.id).map(|mailbox| {
        let scope = Scope::Mailbox(mailbox.id);
        let row = SidebarRow::new(mailbox.title())
            .icon(mailbox_icon(mailbox.role))
            .depth(u8::try_from(mailbox.depth()).unwrap_or(u8::MAX));
        let unread = if counts_unread(mailbox) { store.unread_count(scope) } else { 0 };
        finish::<H>(row, scope, unread, selected, k)
    });
    SidebarSection::new(account.title()).key(format!("account-{}", account.id.0)).rows(rows)
}

fn finish<H: SidebarHost>(row: SidebarRow, scope: Scope, unread: usize, selected: Scope, k: &Kit) -> El {
    let mut row = row.selected(selected == scope).on_select(move |host: &mut H, tx| host.select_scope(scope, tx));
    if unread > 0 {
        row = row.badge(unread.to_string());
    }
    row.build(k).key(row_key(scope))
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
