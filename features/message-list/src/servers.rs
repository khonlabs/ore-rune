//! Searching the servers, beside the store's own search: mail a sync never brought in is found only
//! on its server. The servers are asked once typing pauses on a query worth their time ([`PAUSE`],
//! [`SearchQuery::is_specific_enough_for_server`]), or at once on Return or Search on Server. Their
//! hits join the results as they come; further pages are asked for as the end of the results comes
//! near, until a server fails, when the person asks again.
//!
//! A footer row under the results says which servers are being searched, or why one couldn't be,
//! with a button to ask again; an empty search says the same in place of its rows.

use ore_core::server_search::Search;
use ore_core::{Account, AccountId, Scope, SearchQuery, ServerError};
use ore_ui::{Scheme, space, widgets};
use rune::{Align, El, col, row};
use rune_kit::{Button, ControlSize, Kit, Loader};

use crate::{MessageListHost, near_end};

/// Seconds typing must pause before the servers are asked for what the field holds.
pub(crate) const PAUSE: f64 = 0.8;

/// The footer row's key.
pub(crate) const FOOTER: &str = "message-search-servers";

/// What an empty search says when no account has anywhere on its server for it to look.
const NO_SERVER: &str = "No account has a mailbox on its server for this search. Showing mail on this computer.";

/// The search on the servers for the results the list shows, once they were asked for it.
pub(crate) fn shown<H: MessageListHost>(host: &H) -> Option<&Search> {
    let list = host.message_list();
    let found = list.search.shown()?;
    let area = list.area(host.scope());
    host.server_search().filter(|search| search.is_for(&found.query, area))
}

/// The field's query changed at `now`, the window's clock: the servers are asked for it once typing
/// pauses, when it is worth their time. A search of them for anything else stops.
pub(crate) fn typed<H: MessageListHost>(host: &mut H, now: f64) {
    let Some((query, area)) = field_search(host) else { return stop(host) };
    if host.server_search().is_some_and(|search| search.is_for(&query, area)) {
        host.message_list_mut().servers_due = None;
        return;
    }
    stop(host);
    let worth = host.can_search_servers() && query.is_specific_enough_for_server();
    host.message_list_mut().servers_due = worth.then_some(now + PAUSE);
}

/// Where the search looks changed: the servers are asked again at once, when what the field holds
/// is worth their time; a search of them for anything else stops.
pub(crate) fn moved<H: MessageListHost>(host: &mut H) {
    match field_search(host) {
        Some((query, _)) if query.is_specific_enough_for_server() => ask_now(host),
        _ => stop(host),
    }
}

/// Asks the servers for what the field holds, at once: Return, or Search on Server. When they were
/// asked for it already, asks again only those that failed.
pub(crate) fn ask_now<H: MessageListHost>(host: &mut H) {
    host.message_list_mut().servers_due = None;
    let Some((query, area)) = field_search(host) else { return };
    if !host.can_search_servers() {
        return;
    }
    match host.server_search().filter(|search| search.is_for(&query, area)) {
        Some(search) if search.failures().next().is_some() => host.more_results(true),
        Some(_) => {}
        None => host.search_servers(Some((query, area))),
    }
}

/// Searches the servers no more, nor asks them once typing pauses.
pub(crate) fn stop<H: MessageListHost>(host: &mut H) {
    host.message_list_mut().servers_due = None;
    if host.server_search().is_some() {
        host.search_servers(None);
    }
}

/// Asks the servers for what the field holds once typing has paused by `now`, the window's clock,
/// and for their next pages as the end of the results comes near. True when it asked.
pub(crate) fn poll<H: MessageListHost>(host: &mut H, now: f64) -> bool {
    if host.message_list().servers_due.is_some_and(|due| now >= due) {
        ask_now(host);
        return true;
    }
    ask_more(host)
}

/// Asks the servers for their next pages while the end of the results shows or comes near, none is
/// still reading a page, and none failed: the person asks again for those. True when it asked.
pub(crate) fn ask_more<H: MessageListHost>(host: &mut H) -> bool {
    let wanted = shown(host).is_some_and(|search| search.has_more() && is_quiet(search));
    if !wanted || !near_end(host) {
        return false;
    }
    host.more_results(false);
    true
}

/// Whether the list ends in a footer row: while it shows a search's results, and has something to
/// say of the servers' search for them, or a button to start it.
pub(crate) fn has_footer<H: MessageListHost>(host: &H) -> bool {
    if host.message_list().search.shown().is_none() || !host.can_search_servers() {
        return false;
    }
    match shown(host) {
        Some(search) => !is_quiet(search) || search.has_more() || search.reaches_none(),
        // Once typing pauses, the servers are asked, and the row comes with what they say.
        None => host.message_list().servers_due.is_none(),
    }
}

/// The row after the last result while the list has one ([`has_footer`]): which servers are being
/// searched, a spinner while more results come, or a button that asks for them; and why each
/// server that couldn't be searched wasn't.
pub(crate) fn footer<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let mut content = col().w_full().center().gap(space::SM);
    match shown(host) {
        Some(search) => {
            if let Some(status) = status(host, search, k) {
                content = content.child(status);
            }
            for line in told(host, search) {
                content = content.child(note(k, line));
            }
        }
        None => content = content.child(search_on_server::<H>(k)),
    }
    col().key(FOOTER).w_full().center().px(space::MD).py(space::MD).child(content)
}

/// What an empty search shows: a spinner while the servers search, or are about to; else no
/// results, why, and a button to ask the servers, again or for more. `detail` is what it says when
/// the servers have nothing to add.
pub(crate) fn empty<H: MessageListHost>(host: &H, scheme: &Scheme, detail: String) -> El {
    let k = &scheme.kit;
    let search = shown(host);
    if host.message_list().servers_due.is_some() || search.is_some_and(goes_on) {
        return col()
            .w_full()
            .h_full()
            .center()
            .gap(space::SM)
            .child(loader(k, "Searching servers"))
            .child(rune::text("Searching…").font(k.ty.small).color(k.c.text_muted));
    }
    let Some(search) = search else {
        return match host.can_search_servers() {
            true => widgets::empty_state_with_actions(k, "No Results", &detail, search_on_server::<H>(k)),
            false => widgets::empty_state(k, "No Results", &detail),
        };
    };
    let told = told(host, search);
    let detail = if told.is_empty() { detail } else { told.join("\n") };
    match again::<H>(search, k) {
        Some(button) => widgets::empty_state_with_actions(k, "No Results", &detail, button),
        None => widgets::empty_state(k, "No Results", &detail),
    }
}

/// The search the field holds, and where it looks: none while it holds nothing.
fn field_search<H: MessageListHost>(host: &H) -> Option<(SearchQuery, Scope)> {
    let list = host.message_list();
    Some((list.search.query()?.clone(), list.area(host.scope())))
}

/// Whether no server is reading a page of `search`, and none failed.
fn is_quiet(search: &Search) -> bool {
    search.reading().next().is_none() && search.failures().next().is_none()
}

/// Whether `search` goes on without the person: a server reads a page, or some have more and
/// none failed, so their next pages are asked for on their own.
fn goes_on(search: &Search) -> bool {
    search.reading().next().is_some() || (search.has_more() && search.failures().next().is_none())
}

/// What the footer shows of how `search` stands, above what it tells: the servers being searched,
/// a spinner while more results come on their own, or a button that asks for them.
fn status<H: MessageListHost>(host: &H, search: &Search, k: &Kit) -> Option<El> {
    let reading: Vec<&str> = search.reading().map(|account| title(host, account)).collect();
    if !reading.is_empty() {
        let label = format!("Searching {}…", names(&reading));
        return Some(
            row()
                .center()
                .gap(space::SM)
                .child(loader(k, &label))
                .child(rune::text(label).font(k.ty.small).color(k.c.text_muted)),
        );
    }
    if goes_on(search) {
        return Some(loader(k, "Loading more results"));
    }
    again::<H>(search, k)
}

/// The button that asks the servers again: for more results while some have more, else for what
/// failed. None when nothing failed and none has more.
fn again<H: MessageListHost>(search: &Search, k: &Kit) -> Option<El> {
    let failed = search.failures().next().is_some();
    let label = match (search.has_more(), failed) {
        (true, _) => "More Results",
        (false, true) => "Try Again",
        (false, false) => return None,
    };
    Some(
        Button::new(label)
            .control_size(ControlSize::Small)
            .on_press(|host: &mut H| host.more_results(true))
            .build(k)
            .key("message-search-again"),
    )
}

/// What `search` has to tell of the servers: why each that couldn't be searched wasn't, or that
/// none has anywhere to look.
fn told<H: MessageListHost>(host: &H, search: &Search) -> Vec<String> {
    if search.reaches_none() {
        return vec![NO_SERVER.to_owned()];
    }
    search.failures().map(|(account, why)| failure(title(host, account), why)).collect()
}

/// Why the server of the account called `name` couldn't be searched, and what the results hold.
fn failure(name: &str, why: &ServerError) -> String {
    match why {
        ServerError::Unavailable(_) => format!("Couldn’t reach {name}. Showing mail on this computer."),
        ServerError::RateLimited(_) => format!("{name} asked Ore to slow down. Try again in a minute."),
        ServerError::SignInRefused(_) | ServerError::NoCredentials => {
            format!("Sign in to {name} again to search its server.")
        }
        ServerError::Refused(why) => format!("{name} can’t search for this on its server. {why}"),
        ServerError::Garbled(why) => format!("Couldn’t search {name}: {why}"),
    }
}

/// The name Ore shows for `account`.
fn title<H: MessageListHost>(host: &H, account: AccountId) -> &str {
    host.store().account(account).map_or("an account", Account::title)
}

/// `names` as a sentence lists them: "iCloud", "iCloud and Work", "iCloud, Work and Demo".
fn names(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// A line the footer tells, small and centred.
fn note(k: &Kit, line: String) -> El {
    rune::text(line).font(k.ty.small).color(k.c.text_muted).wrap().align(Align::Center)
}

/// A small spinner, read out as `label`.
fn loader(k: &Kit, label: &str) -> El {
    Loader::new().size(space::MD).color(k.c.icon_faint).build(k).label(label.to_owned())
}

/// The button that asks the servers for what the field holds, which typing didn't.
fn search_on_server<H: MessageListHost>(k: &Kit) -> El {
    Button::new("Search on Server")
        .control_size(ControlSize::Small)
        .on_press(ask_now::<H>)
        .build(k)
        .key("message-search-on-server")
}

#[cfg(test)]
mod tests;
