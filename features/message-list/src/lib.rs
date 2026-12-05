//! The message list: what the open scope shows, newest first, or what a search finds, as
//! virtualised rows (only the rows on screen are built, however long the list). Choosing a row,
//! by pointer or with [`step`], goes through [`MessageListHost::select_message`].
//!
//! Above the rows, a search field takes Gmail's operators ([`SearchQuery`]). Words a search looks
//! for in bodies are found by the host off the UI thread ([`MessageListHost::find_in_bodies`],
//! answered with [`found`]), and each result on screen shows where in its body it has them
//! ([`MessageListHost::cut_excerpts`], answered with [`excerpts_cut`]).

#![forbid(unsafe_code)]

mod excerpts;
mod field;
mod row;
mod search;

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::ops::Range;
use std::rc::Rc;

use ore_core::search::BodyHits;
use ore_core::{MailStore, MailboxRole, MessageId, Scope, SearchQuery, TimeZone};
use ore_ui::{Scheme, format, space, widgets};
use rune::{Derived, El, GrowthSpec, ScrollSpec, TextEdit, Tx, col};

pub use excerpts::ExcerptRequest;
use excerpts::Excerpts;
pub use search::BodySearch;
use search::{Effect, Event, Search};

/// A row's height: three lines of text and their padding, on the 8 pt grid.
pub const ROW_HEIGHT: f32 = 9.0 * space::GRID;

/// What the list needs from the app that embeds it.
pub trait MessageListHost: 'static {
    fn store(&self) -> &MailStore;
    fn scope(&self) -> Scope;
    fn selected_message(&self) -> Option<MessageId>;
    fn select_message(&mut self, message: MessageId, tx: &mut Tx);
    fn message_list(&self) -> &MessageList;
    fn message_list_mut(&mut self) -> &mut MessageList;
    /// Finds the bodies holding what `search` looks for, off the UI thread, and hands them to
    /// [`found`].
    fn find_in_bodies(&mut self, search: BodySearch);
    /// Cuts the excerpts `request` asks for, off the UI thread, and hands them to
    /// [`excerpts_cut`].
    fn cut_excerpts(&mut self, request: ExcerptRequest);
}

/// The list's own state.
#[derive(Default)]
pub struct MessageList {
    /// The rows shown, kept until what they come from changes.
    rows: Derived<Vec<MessageId>>,
    /// What the search field holds.
    field: TextEdit,
    search: Search,
    /// Where a search looks; back to All Mail when the search ends.
    within: Within,
    excerpts: Excerpts,
    /// The rows on screen, by index.
    visible: Range<usize>,
}

/// Where a search looks, short of what its `in:` says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Within {
    /// All Mail: everything but Trash and Junk.
    #[default]
    AllMail,
    /// The scope open in the sidebar.
    Scope,
}

impl MessageList {
    /// Where a search looks, with `scope` open.
    fn area(&self, scope: Scope) -> Scope {
        match self.within {
            Within::AllMail => Scope::AllMail,
            Within::Scope => scope,
        }
    }
}

/// What the rows come from, to know them by.
#[derive(Hash)]
enum Listing<'a> {
    Scope(Scope),
    Search { query: &'a SearchQuery, found_at: Option<u64>, area: Scope },
}

/// The rows shown: the open scope's messages, or a search's results, newest first. Put together
/// once per change to the store or to what they come from, however many rows and handlers ask.
pub fn rows<H: MessageListHost>(host: &H) -> Rc<Vec<MessageId>> {
    let (store, list, scope) = (host.store(), host.message_list(), host.scope());
    match list.search.shown() {
        None => list
            .rows
            .get_or_compute((Listing::Scope(scope), store.revision()), || store.messages_in(scope).into_owned()),
        Some(found) => {
            let area = list.area(scope);
            let listing = Listing::Search { query: &found.query, found_at: found.found_at, area };
            list.rows.get_or_compute((listing, store.revision()), || {
                store.search(&found.query, area, format::now(), &TimeZone::system(), &*found.hits)
            })
        }
    }
}

/// What the toolbar calls what the list shows.
pub fn title<H: MessageListHost>(host: &H) -> &str {
    match host.message_list().search.shown() {
        Some(_) => "Search",
        None => host.store().title(host.scope()),
    }
}

pub fn view<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
    col().key("message-list").w_full().h_full().min_h(0.0).child(field::view(host, scheme)).child(listing(host, scheme))
}

/// The rows, or what an empty list says. A list scrolls on its own: another scope, or starting
/// or ending a search, starts at the top.
fn listing<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let store = host.store();
    let scope = host.scope();
    let list = host.message_list();
    let ids = rows(host);
    if ids.is_empty() {
        return match list.search.shown() {
            Some(found) => widgets::empty_state(k, "No Results", &no_results_detail(host, &found.query)),
            None => widgets::empty_state(k, &format!("{} is empty", store.title(scope)), empty_detail(store, scope)),
        }
        .key("message-list-empty");
    }

    let selected = host.selected_message().filter(|id| ids.contains(id)).map(row::key);
    let row_scheme = scheme.clone();
    let now = format::now();
    let rows_el = col()
        .key("message-rows")
        .w_full()
        .role("listbox")
        .label(title(host).to_owned())
        .growth(GrowthSpec::default())
        .virtual_rows(
            ids.len(),
            ROW_HEIGHT,
            |host: &H, i| match rows(host).get(i) {
                Some(id) => Cow::Owned(row::key(*id)),
                None => Cow::Borrowed(""),
            },
            move |host: &H, i| row::build(host, i, &row_scheme, now),
        )
        .reveal_selected(true)
        .virtual_selected_row(selected.as_deref())
        .on_visible_rows(|host: &mut H, visible| {
            host.message_list_mut().visible = visible;
            ask_excerpts(host);
            false
        });

    let scroll_key = match list.search.shown() {
        Some(_) => Cow::Borrowed("message-scroll-search"),
        None => Cow::Owned(format!("message-scroll-{}", scope_key(scope))),
    };
    col().key(scroll_key).w_full().grow(1.0).min_h(0.0).px(space::SM).scroll(ScrollSpec::default()).child(rows_el)
}

/// Moves the selection `by` rows (negative is up), stopping at the first and last message. With
/// nothing selected, a step down selects the first message and a step up the last. Returns
/// whether the selection changed.
pub fn step<H: MessageListHost>(host: &mut H, by: isize, tx: &mut Tx) -> bool {
    let ids = rows(host);
    let Some(last) = ids.len().checked_sub(1) else { return false };
    let current = host.selected_message().and_then(|id| ids.iter().position(|m| *m == id));
    let target = match current {
        Some(i) => i.saturating_add_signed(by).min(last),
        None if by < 0 => last,
        None => 0,
    };
    if current == Some(target) {
        return false;
    }
    host.select_message(ids[target], tx);
    true
}

/// The row a list falls back on when `message` leaves it: the one below, or above when it was
/// the last. `None` when it isn't listed or was the only one.
pub fn neighbour<H: MessageListHost>(host: &H, message: MessageId) -> Option<MessageId> {
    let ids = rows(host);
    let i = ids.iter().position(|m| *m == message)?;
    ids.get(i + 1).or_else(|| ids.get(i.checked_sub(1)?)).copied()
}

/// Puts typing in the search field, its text selected to type over, as ⌘F does.
pub fn focus_search<H: MessageListHost>(host: &mut H) {
    let field = &mut host.message_list_mut().field;
    field.focused = true;
    field.set_selection(0, field.text.len());
}

/// Searches for `input` as if it were typed into the field.
pub fn search_for<H: MessageListHost>(host: &mut H, input: &str) {
    host.message_list_mut().field = TextEdit::new(input);
    typed(host);
}

/// Ends the search, emptying the field: the list shows the open scope again.
pub fn end_search<H: MessageListHost>(host: &mut H) {
    host.message_list_mut().field.clear();
    typed(host);
}

/// Takes in the bodies found for `asked`. True when the list shows a search's results it didn't.
pub fn found<H: MessageListHost>(host: &mut H, asked: BodySearch, hits: BodyHits) -> bool {
    let finding = host.message_list().search.is_finding();
    run(host, Event::Found { asked, hits });
    finding && !host.message_list().search.is_finding()
}

/// Takes in the excerpts cut for `request`, one for each of its messages. True when a row shows
/// one it didn't.
pub fn excerpts_cut<H: MessageListHost>(host: &mut H, request: ExcerptRequest, cut: Vec<Option<String>>) -> bool {
    host.message_list_mut().excerpts.cut(request, cut)
}

/// Finds a search's words in bodies again when the store's text changed since they were found:
/// for after each change is passed on to whatever finds them.
pub fn refresh<H: MessageListHost>(host: &mut H) {
    let text_revision = host.store().text_revision();
    run(host, Event::Changed { text_revision });
}

/// Whether everything the list asked of the host has come: a search's bodies, and the excerpts
/// of the rows on screen.
pub fn is_settled<H: MessageListHost>(host: &H) -> bool {
    let list = host.message_list();
    !list.search.is_finding() && list.excerpts.is_settled()
}

/// The field's text changed: searches for what it now says.
fn typed<H: MessageListHost>(host: &mut H) {
    let text_revision = host.store().text_revision();
    let query = SearchQuery::parse(&host.message_list().field.text);
    run(host, Event::Typed { query, text_revision });
}

/// Moves the search on by `event`, has the host find what that asks, and asks for the excerpts
/// the rows on screen now show.
fn run<H: MessageListHost>(host: &mut H, event: Event) {
    let list = host.message_list_mut();
    let effect = search::step(&mut list.search, event);
    if matches!(list.search, Search::Off) {
        list.within = Within::default();
        list.excerpts = Excerpts::default();
    }
    match effect {
        Effect::None => {}
        Effect::Find(asked) => host.find_in_bodies(asked),
    }
    ask_excerpts(host);
}

/// Searches `within`, from now on.
fn search_within<H: MessageListHost>(host: &mut H, within: Within) {
    host.message_list_mut().within = within;
    ask_excerpts(host);
}

/// Asks for the excerpts of the rows on screen that haven't been asked for, while a search with
/// words to mark is shown.
fn ask_excerpts<H: MessageListHost>(host: &mut H) {
    let Some(marks) = host.message_list().search.shown().map(|found| found.marks.clone()) else { return };
    if marks.body.is_empty() {
        return;
    }
    let ids = rows(host);
    let visible = host.message_list().visible.clone();
    let on_screen = ids.get(visible).unwrap_or_default().iter().copied();
    if let Some(request) = host.message_list_mut().excerpts.ask(&marks.body, on_screen) {
        host.cut_excerpts(request);
    }
}

/// What an empty list says comes here.
fn empty_detail(store: &MailStore, scope: Scope) -> &'static str {
    let role = match scope {
        Scope::Flagged => return "Flag a message to keep it here.",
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

/// A scope as part of an element's key.
fn scope_key(scope: Scope) -> Cow<'static, str> {
    match scope {
        Scope::AllInboxes => Cow::Borrowed("all-inboxes"),
        Scope::AllSent => Cow::Borrowed("all-sent"),
        Scope::AllMail => Cow::Borrowed("all-mail"),
        Scope::Flagged => Cow::Borrowed("flagged"),
        Scope::Mailbox(id) => Cow::Owned(format!("mailbox-{}", id.0)),
    }
}
