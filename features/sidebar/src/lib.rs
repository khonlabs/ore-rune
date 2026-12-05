//! The mailbox sidebar: every mailbox in the store, its unread count, and which one is open.
//! Choosing a mailbox goes through [`SidebarHost::select_mailbox`]; what opening it means (which
//! message to show next) is the host's decision.

#![forbid(unsafe_code)]

use ore_core::{MailStore, Mailbox, MailboxId, MailboxRole};
use ore_ui::{Scheme, icons};
use rune::{El, Icon, Tx};
use rune_kit::Kit;
use rune_kit::shell::{Sidebar, SidebarRow, SidebarSection};

/// What the sidebar needs from the app that embeds it.
pub trait SidebarHost: 'static {
    fn store(&self) -> &MailStore;
    fn selected_mailbox(&self) -> Option<MailboxId>;
    fn select_mailbox(&mut self, mailbox: MailboxId, tx: &mut Tx);
}

pub fn view<H: SidebarHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let store = host.store();
    let selected = host.selected_mailbox();
    let rows = store.mailboxes().iter().map(|mailbox| row::<H>(mailbox, store.unread_count(mailbox.id), selected, k));
    Sidebar::new().label("Mailboxes").section(SidebarSection::new("Mailboxes").key("mailboxes").rows(rows)).build(k)
}

fn row<H: SidebarHost>(mailbox: &Mailbox, unread: usize, selected: Option<MailboxId>, k: &Kit) -> El {
    let id = mailbox.id;
    let mut row = SidebarRow::new(mailbox.name.clone())
        .icon(icon(mailbox.role))
        .selected(selected == Some(id))
        .on_select(move |host: &mut H, tx| host.select_mailbox(id, tx));
    // Counting unread mail in Sent or Trash is noise: only places mail arrives show it.
    if unread > 0 && counts_unread(mailbox.role) {
        row = row.badge(unread.to_string());
    }
    row.build(k).key(format!("mailbox-{}", id.0))
}

fn counts_unread(role: MailboxRole) -> bool {
    matches!(role, MailboxRole::Inbox | MailboxRole::Custom)
}

fn icon(role: MailboxRole) -> &'static Icon {
    match role {
        MailboxRole::Inbox => &icons::INBOX,
        MailboxRole::Drafts => &icons::DRAFTS,
        MailboxRole::Sent => &icons::SENT,
        MailboxRole::Archive => &icons::ARCHIVE,
        MailboxRole::Trash => &icons::TRASH,
        MailboxRole::Custom => &icons::FOLDER,
    }
}
