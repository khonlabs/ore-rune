//! What a list with no rows says in their place.

use ore_core::{MailStore, MailboxRole, Scope, SearchQuery};
use ore_ui::{Scheme, widgets};
use rune::El;

use crate::{MessageListHost, older, servers, tabs};

/// What a list with no rows says: that the search found nothing, or, in place of what the open
/// scope or the tab shown says, the older mail its servers hold.
pub(crate) fn view<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
    let (k, store, scope) = (&scheme.kit, host.store(), host.scope());
    let says = if let Some(found) = host.message_list().search.shown() {
        servers::empty(host, scheme, no_results_detail(host, &found.query))
    } else if let Some(older) = older::empty(host, scheme) {
        return older;
    } else if let Some((category, _)) = tabs::filter(host) {
        widgets::empty_state(k, &format!("{} is empty", category.title()), category.detail())
    } else {
        widgets::empty_state(k, &format!("{} is empty", store.title(scope)), empty_detail(store, scope))
    };
    says.key("message-list-empty")
}

/// What an empty scope says comes here.
fn empty_detail(store: &MailStore, scope: Scope) -> &'static str {
    let role = match scope {
        Scope::Flagged => return "Flag a message to keep it here.",
        Scope::Snoozed => return "Snooze a message to set it aside until later.",
        Scope::AllInboxes => MailboxRole::Inbox,
        Scope::AllSent => MailboxRole::Sent,
        Scope::AllMail => MailboxRole::AllMail,
        Scope::Mailbox(id) => store.mailbox(id).map_or(MailboxRole::Custom, |m| m.role),
    };
    match role {
        MailboxRole::Inbox => "New mail arrives here.",
        MailboxRole::Flagged => "Flag a message to keep it here.",
        MailboxRole::Drafts => "Messages you save to finish later appear here.",
        MailboxRole::Sent => "Mail you send appears here.",
        MailboxRole::Archive => "Mail you archive appears here.",
        MailboxRole::AllMail => "Every message you keep appears here.",
        MailboxRole::Junk => "Mail that looks like junk lands here.",
        MailboxRole::Trash => "Mail you move to Trash appears here.",
        MailboxRole::Important | MailboxRole::Custom => "Messages filed here appear in this list.",
    }
}

/// What a search that finds nothing says: where it looked, when that was less than All Mail.
fn no_results_detail<H: MessageListHost>(host: &H, query: &SearchQuery) -> String {
    let list = host.message_list();
    let scope = host.scope();
    if query.location.is_none() && list.area(scope) != Scope::AllMail {
        format!("Nothing in {} matches. Try searching All Mail.", host.store().title(scope))
    } else {
        "Nothing matches your search.".to_owned()
    }
}
