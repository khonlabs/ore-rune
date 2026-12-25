//! The message list: what the open scope shows, newest first, or what a search finds, as
//! virtualised rows (only the rows on screen are built, however long the list), each led by its
//! sender's face: the logo of the company they write from where the host has one
//! ([`MessageListHost::logo`], for those on screen: [`faces`]), else their initials. Rows are chosen
//! as in the system's lists: a click chooses one, ⌘-click adds or takes out one, ⇧-click runs from
//! the last chosen; [`step`], [`extend`] and [`choose_all`] do the same from the keyboard, and
//! Gmail's keys check rows without opening them ([`check`], [`move_on`], [`pick`]). Each goes to
//! [`MessageListHost::choose`] as a [`selection::Event`], and the list keeps several chosen rows to
//! the ones it shows. A secondary press on a row (right-click, ⌃-click, the Menu key)
//! asks the host for its context menu ([`MessageListHost::open_menu`]), and the rows the menu acts
//! on show outlined while it is open. The pointer over a row shows Gmail's buttons for it alone:
//! archive or trash it, mark it read or not, flag it ([`MessageListHost::act`], [`RowAct`]), and a
//! press on its face checks it. A press on a row that travels carries it out of the list,
//! with every chosen row when it is one of them, for what in the window takes mail let go on it
//! ([`carrying`]).
//!
//! Over an inbox's rows stand the tabs of the Inbox, as Gmail has them ([`tabs`]): All, Primary and
//! each category the person keeps a tab for, each saying which of its mail the rows show.
//!
//! Above the rows, a search field takes Gmail's operators ([`SearchQuery`]). Words a search looks
//! for in bodies are found by the host off the UI thread ([`MessageListHost::find_in_bodies`],
//! answered with [`found`]), and each result on screen shows where in its body it has them
//! ([`MessageListHost::cut_excerpts`], answered with [`excerpts_cut`]).
//!
//! A search looks on the servers too, for mail a sync never brought in: once typing pauses on a
//! query worth a server's time, or at once on Return ([`MessageListHost::search_servers`]). Their
//! hits join the results as they come, and further pages are asked for as the end of the results
//! comes near ([`MessageListHost::more_results`]).
//!
//! Under the last row, older mail than the list shows is asked for from the servers that hold it
//! as the end of the list comes near ([`MessageListHost::load_older`]), and shows loading or why it
//! couldn't be had ([`OlderMail`]).
//!
//! Over the rows, newer mail than the top that comes on its own while the person reads further
//! down is brought to them as they chose ([`came`], [`MessageListHost::newer_mail`]): a button at
//! the foot of the list goes up to it, or the list goes up on its own.
//!
//! Each row shows as much of its message as the person chose ([`MessageListHost::density`]): in
//! full, three lines of it, or compact, one ([`row_height`]). The rows lie under headers naming
//! the period their mail came in, Today, Yesterday, the week before, then month by month
//! ([`Period`]), each held at the top while its rows scroll under it.

#![forbid(unsafe_code)]

mod carrying;
mod checking;
mod excerpts;
mod field;
mod hover;
mod lines;
mod motion;
mod newer;
mod older;
mod row;
mod search;
mod servers;
mod tabs;

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::ops::Range;
use std::rc::Rc;

use ore_core::density::Density;
use ore_core::newer::Reveal;
use ore_core::search::BodyHits;
use ore_core::selection::{Event as Choice, Rows};
use ore_core::server_search;
use ore_core::{
    Action, Category, Gathering, MailStore, MailboxRole, Message, MessageId, Scope, SearchQuery, Selection, TabCounts,
    Tabs, Timestamp,
};
use ore_ui::format::Period;
use ore_ui::keys::Paging;
use ore_ui::{Scheme, format, space, widgets};
use rune::{El, GrowthSpec, Image, PointerPress, ScrollSpec, Selector, TextEdit, Tx, col};

pub use checking::{Pick, check, move_on, open, pick};
pub use excerpts::ExcerptRequest;
use excerpts::Excerpts;
pub use hover::RowAct;
pub use lines::HEADER_HEIGHT;
use lines::{Line, Lines};
pub use motion::{Shown, shown};
use newer::Place;
pub use newer::came;
pub use older::OlderMail;
pub use search::BodySearch;
use search::{Effect, Event, Search};
pub use tabs::{choose as choose_tab, reveal};

/// A row's height, on the 8 pt grid, as it shows its message: three lines of text and their
/// padding in full, one line around a small face in compact.
pub fn row_height(density: Density) -> f32 {
    match density {
        Density::Full => 10.0 * space::GRID,
        Density::Compact => 5.0 * space::GRID,
    }
}

/// How many rows short of the end more is asked for (older mail, a search's next pages), so that
/// it comes before the person reaches the end: about two screens of rows.
const AHEAD: usize = 25;

/// What the list needs from the app that embeds it.
pub trait MessageListHost: 'static {
    fn store(&self) -> &MailStore;
    fn scope(&self) -> Scope;
    /// The messages chosen in the list.
    fn selection(&self) -> &Selection;
    /// Moves what is chosen on by `event`, read against the rows the list shows ([`rows`]).
    fn choose(&mut self, event: Choice);
    /// Opens the context menu of `row` where the person pressed it, `at`.
    fn open_menu(&mut self, row: MessageId, at: PointerPress);
    /// Opens the times `row` can be snoozed until, in a menu at `at`: under its Snooze button.
    fn open_snooze_menu(&mut self, row: MessageId, at: PointerPress);
    /// The messages a context menu is open on: their rows show outlined.
    fn menu_messages(&self) -> &[MessageId];
    /// Whether a row is a conversation, standing for every message of it the list shows
    /// ([`stood_for`]), rather than a message.
    fn conversations(&self) -> bool;
    /// Does `act` to `row` alone, from a button of its own ([`RowAct`]): to the message, or the
    /// conversation the row stands for.
    fn act(&mut self, row: MessageId, act: RowAct);
    /// Goes on with `message`, a draft: what a double-click on its row does.
    fn edit_draft(&mut self, message: MessageId);
    fn message_list(&self) -> &MessageList;
    fn message_list_mut(&mut self) -> &mut MessageList;
    /// Finds the bodies holding what `search` looks for, off the UI thread, and hands them to
    /// [`found`].
    fn find_in_bodies(&mut self, search: BodySearch);
    /// Cuts the excerpts `request` asks for, off the UI thread, and hands them to
    /// [`excerpts_cut`].
    fn cut_excerpts(&mut self, request: ExcerptRequest);
    /// Whether the open scope's servers hold older mail than the store does, and how asking for it
    /// stands.
    fn older_mail(&self) -> OlderMail;
    /// Asks the open scope's servers for a batch of the older mail they hold: `again` when the
    /// person asks after it failed.
    fn load_older(&mut self, again: bool);
    /// Whether any account is kept in step with a server, for a search to ask.
    fn can_search_servers(&self) -> bool;
    /// The search on the servers the list last asked for, and how it stands; none before, or once
    /// it was stopped.
    fn server_search(&self) -> Option<&server_search::Search>;
    /// Asks the servers of the accounts it reaches what the search for a query from a scope finds,
    /// in place of any search of them before; with none, stops searching them.
    fn search_servers(&mut self, search: Option<(SearchQuery, Scope)>);
    /// Asks each server with more results for its next page: `again`, each whose page failed too.
    fn more_results(&mut self, again: bool);
    /// The logo of the company `email` writes from, where one is to be had and the person shows
    /// them: its rows show it in place of the sender's initials.
    fn logo(&self, email: &str) -> Option<&Image>;
    /// Which categories have tabs of their own over an inbox's rows ([`Tabs`]): with none, an
    /// inbox is one list.
    fn tabs(&self) -> Tabs;
    /// Sorts `messages` into `category`'s tab, with all mail from their senders from now on, as
    /// rows let go on its tab are ([`ore_core::Action::Sort`]).
    fn sort(&mut self, messages: &[MessageId], category: Category);
    /// How newer mail than the top of the list, come in while the person reads further down, is
    /// brought to them ([`came`]).
    fn newer_mail(&self) -> Reveal;
    /// How much of its message each row shows: three lines, or one ([`row_height`]).
    fn density(&self) -> Density;
}

/// The list's own state.
#[derive(Default)]
pub struct MessageList {
    /// The rows shown, kept until what they come from changes.
    rows: Selector<Gathering>,
    /// The rows under the headers of their periods, kept until the rows or the day change.
    lines: Selector<Lines>,
    /// What the search field holds.
    field: TextEdit,
    search: Search,
    trail: search::Trail,
    /// Where a search looks; back to All Mail when the search ends.
    within: Within,
    excerpts: Excerpts,
    /// The rows on screen, by index among the rows (not the lines, headers among them), as they
    /// were last seen.
    visible: Range<usize>,
    /// What the list showed when its rows on screen were last seen.
    seen_in: Option<List>,
    /// When the servers are asked for what the field holds, on the window's clock: once typing
    /// has paused on a query worth their time.
    servers_due: Option<f64>,
    /// When the day the rows' dates count from ends, as last looked: "Yesterday" and the weekdays
    /// move on past it, or as soon as the clock or the time zone moves to another day.
    dates_until: Option<Timestamp>,
    /// The rows the pointer carries out of the list: none while it carries nothing.
    carried: Vec<MessageId>,
    /// The tab of the Inbox chosen, for the inboxes' rows: none for All.
    tab: Option<Category>,
    /// The tab rows carried out of the list are held over: none while they are over no tab.
    held_over: Option<Category>,
    /// How much is unread under each tab, kept until what it counts changes.
    counts: Selector<TabCounts>,
    /// Where the person is in the rows, as far as newer mail than their top goes.
    place: Place,
}

/// Which list shows. Each scrolls on its own, and another crossfades in: the end seen of one is
/// not the end of the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    /// The open scope's mail, or the tab of it shown.
    Scope(Scope, Option<Category>),
    /// A search's results, wherever it looks.
    Search,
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

/// Which list shows.
fn list<H: MessageListHost>(host: &H) -> List {
    match host.message_list().search.shown() {
        Some(_) => List::Search,
        None => List::Scope(host.scope(), tabs::filter(host).map(|(category, _)| category)),
    }
}

/// What the rows come from, to know them by.
#[derive(Hash)]
enum Listing<'a> {
    /// The open scope's mail, or the tab of it shown.
    Scope(Scope, Option<(Category, Tabs)>),
    Search {
        query: &'a SearchQuery,
        found_at: Option<u64>,
        area: Scope,
        servers: Option<ServersFound>,
    },
}

/// How far the servers' search for what the list shows has got, to know its rows by: its
/// number, how many hits it found, and how far back its pages reached.
type ServersFound = (u64, usize, Option<Timestamp>);

/// The rows shown: the open scope's messages (those of the tab shown, when one is), or a search's
/// results, newest first; one a
/// conversation, by its newest message, while the host lists by conversation
/// ([`MessageListHost::conversations`]), each standing for the messages of it shown. Put together
/// once per change to what the store lists or to what they come from, however many rows and handlers
/// ask.
pub fn rows<H: MessageListHost>(host: &H) -> Rc<Gathering> {
    let (store, list, scope) = (host.store(), host.message_list(), host.scope());
    let grouped = host.conversations();
    let rows = |listed: Vec<MessageId>| if grouped { store.gather(&listed) } else { store.gather_by_message(&listed) };
    match list.search.shown() {
        None => {
            let tab = tabs::filter(host);
            list.rows.get_or_compute(((Listing::Scope(scope, tab), grouped), store.listing_revision(scope)), || {
                let listed = store.messages_in(scope);
                rows(match tab {
                    Some((category, tabs)) => store.in_tab(&listed, category, tabs),
                    None => listed,
                })
            })
        }
        Some(found) => {
            let area = list.area(scope);
            let servers = servers::shown(host);
            let progress = servers.map(|search| (search.number(), search.hits().len(), search.frontier()));
            let listing = Listing::Search { query: &found.query, found_at: found.found_at, area, servers: progress };
            list.rows.get_or_compute(((listing, grouped), store.revision()), || {
                rows(list.trail.find(found, area, store, servers.map(server_search::Search::server_hits)))
            })
        }
    }
}

/// The rows as the list lays them out: each run of them in one period under its header. Put
/// together once per change to the rows, or to the day their periods count from.
fn lines<H: MessageListHost>(host: &H) -> Rc<Lines> {
    let rows = rows(host);
    let (list, store) = (host.message_list(), host.store());
    list.lines.get_or_compute((list.rows.revision(), list.dates_until), || {
        let now = format::now();
        let newest: Vec<MessageId> = rows.members().filter_map(|members| members.last().copied()).collect();
        Lines::of(&newest, |id| store.message(*id).map_or(Period::Today, |m| Period::of(m.received, now)))
    })
}

/// The rows as what is chosen reads them ([`MessageListHost::choose`]): each conversation's row
/// as the message chosen of it, where one is, so a message of it opened (one cited, say) stays
/// open, and the conversation stays chosen when a reply takes its row over. The rows themselves
/// while the list is by message. Where the list doesn't show the open or closed message, as once a
/// message found unread is read, its place among them is kept.
pub fn chosen_rows<H: MessageListHost>(host: &H) -> Rows {
    let (rows, store) = (rows(host), host.store());
    let mut listed = rows.to_vec();
    if host.conversations() {
        for place in chosen(host).filter_map(|message| rows.place_of(store, message)) {
            listed[place] = as_chosen(host, rows[place]);
        }
    }
    let place = host.selection().open().or(host.selection().closed()).filter(|message| !listed.contains(message));
    // A conversation lies where the newest message the open scope lists of it does.
    let row = place.map(|message| listed_for(host, message).first().copied().unwrap_or(message));
    Rows::new(listed, row.and_then(|row| rows.gap_for(store, row)))
}

/// Whether the open scope lists `message`, as a row or a message of a conversation's: under
/// whichever tab, and whatever is searched for in it meanwhile.
pub fn lists<H: MessageListHost>(host: &H, message: MessageId) -> bool {
    !listed_for(host, message).is_empty()
}

/// What the open scope lists `message` by, newest first: itself alone, or, where it isn't there
/// and the list is by conversation, those of its conversation that are. Mail thrown away shows
/// with none of the rest of its conversation, only where it was thrown.
fn listed_for<H: MessageListHost>(host: &H, message: MessageId) -> Vec<MessageId> {
    let store = host.store();
    let is_listed = |id: &MessageId| store.message(*id).is_some_and(|m| store.is_listed(host.scope(), m));
    if is_listed(&message) {
        return vec![message];
    }
    if !host.conversations() || store.message(message).is_none_or(|message| store.is_discarded(message)) {
        return Vec::new();
    }
    store.conversation_at(message).into_iter().rev().filter(is_listed).collect()
}

/// What of the mail is chosen, and where the keyboard is among it, or was as the person closed it.
fn chosen<H: MessageListHost>(host: &H) -> impl Iterator<Item = MessageId> {
    let selection = host.selection();
    selection.messages().chain(selection.closed()).chain(selection.focus())
}

/// The message chosen ([`chosen`]) of what `row` stands for: the row's own, or, while the list is by
/// conversation, any of its conversation's. A chosen row reads so whichever message of it is, but
/// for one thrown away since, by itself, which the row shows no more.
pub(crate) fn chosen_in<H: MessageListHost>(host: &H, row: MessageId) -> Option<MessageId> {
    let (selection, store) = (host.selection(), host.store());
    let is_chosen =
        |id: MessageId| selection.contains(id) || selection.closed() == Some(id) || selection.focus() == Some(id);
    if !host.conversations() || selection.contains(row) {
        return is_chosen(row).then_some(row);
    }
    let shown = store.message(row)?;
    let lies_with = |message: &&Message| store.discarded(message) == store.discarded(shown);
    // Of the conversation, not of all that is chosen: that may be everything the list shows.
    let conversation = store.thread_members(shown.thread).iter().filter_map(|id| store.message(*id));
    let chosen = conversation.filter(lies_with).map(|message| message.id).filter(|id| is_chosen(*id));
    // One chosen before one the keyboard is only on.
    chosen.min_by_key(|id| (!selection.contains(*id), *id))
}

/// `row` as what is chosen knows it, for what the pointer does to it: the message chosen of what it
/// stands for, where one is, so a conversation checked before a reply took its row over is the one
/// ⌘-click, its face, its menu and a drag take. As the host reads what is chosen
/// ([`chosen_rows`]).
pub(crate) fn as_chosen<H: MessageListHost>(host: &H, row: MessageId) -> MessageId {
    chosen_in(host, row).unwrap_or(row)
}

/// The row that shows `message`, or what the list shows of the rest of its conversation
/// ([`Gathering::row_of`]).
pub fn row_of<H: MessageListHost>(host: &H, message: MessageId) -> Option<MessageId> {
    rows(host).row_of(host.store(), message)
}

/// The messages `chosen` stand for ([`Gathering::stood_for`]): each its own message with the
/// copies of it the list shows, or, while the host lists by conversation, every message the list
/// shows of the conversation it is of. So
/// archiving a conversation in the Inbox leaves the person's replies in Sent where they are.
pub fn stood_for<H: MessageListHost>(host: &H, chosen: impl IntoIterator<Item = MessageId>) -> Vec<MessageId> {
    rows(host).stood_for(host.store(), chosen)
}

/// The messages a mark on `chosen` (read, important) goes on ([`Gathering::marked_together`]):
/// each message with the copies of it the list shows, or, while the host lists by conversation,
/// the whole conversation each lies in, as its row reads unread or important while any of it is.
pub fn marked_together<H: MessageListHost>(host: &H, chosen: impl IntoIterator<Item = MessageId>) -> Vec<MessageId> {
    rows(host).marked_together(host.store(), chosen)
}

/// What the rows of `chosen` show, each whole ([`Gathering::whole_rows`]).
pub fn whole_rows<H: MessageListHost>(host: &H, chosen: impl IntoIterator<Item = MessageId>) -> Vec<Vec<MessageId>> {
    rows(host).whole_rows(host.store(), chosen)
}

/// The messages `action` on `chosen` goes on: as far into what their rows show as it goes
/// ([`Gathering::reach`]).
pub fn reach<H: MessageListHost>(host: &H, action: &Action, chosen: &[MessageId]) -> Vec<MessageId> {
    rows(host).reach(host.store(), action, chosen)
}

/// What the bar over the list calls what it shows.
pub fn title<H: MessageListHost>(host: &H) -> &str {
    match host.message_list().search.shown() {
        Some(_) => "Search",
        None => host.store().title(host.scope()),
    }
}

pub fn view<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
    let list = col().key("message-list").w_full().h_full().min_h(0.0);
    let list = list.child(field::view(host, scheme));
    let list = match tabs::view(host, scheme) {
        Some(tabs) => list.child(tabs),
        None => list,
    };
    let list = list.child(listing(host, scheme));
    match newer::button(host, scheme) {
        Some(button) => list.child(button),
        None => list,
    }
}

/// How many messages or conversations the list shows, and how many of the open scope's (of the tab
/// shown, when one is) are unread, counted the same way: "2 unread · 9 conversations". What the bar
/// over the list says after its [`title`].
pub fn count<H: MessageListHost>(host: &H) -> String {
    let shown = rows(host).len();
    if host.message_list().search.shown().is_some() {
        return format!("{shown} {}", if shown == 1 { "result" } else { "results" });
    }
    let (one, many) = if host.conversations() { ("conversation", "conversations") } else { ("message", "messages") };
    let messages = format!("{shown} {}", if shown == 1 { one } else { many });
    let store = host.store();
    let unread = tabs::unread(host).unwrap_or_else(|| {
        if host.conversations() { store.unread_conversations(host.scope()) } else { store.unread_count(host.scope()) }
    });
    match unread {
        0 => messages,
        unread => format!("{unread} unread · {messages}"),
    }
}

/// The rows, or what an empty list says. A list scrolls on its own: another scope, or starting
/// or ending a search, starts at the top.
fn listing<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
    let ids = rows(host);
    if ids.is_empty() {
        return empty(host, scheme);
    }

    // The row in view: the open message, or the end of the run ⇧ last drew.
    let focus = host.selection().focus();
    let in_view = focus.and_then(|focus| ids.row_of(host.store(), focus)).filter(|row| chosen_in(host, *row) == focus);
    let focus = in_view.map(row::key);
    let row_scheme = Rc::new(scheme.clone());
    let now = format::now();
    let laid_out = lines(host);
    // While the servers hold older mail, or have something to say of a search, a footer row
    // follows the last message's.
    let count = laid_out.len() + usize::from(older::has_footer(host) || servers::has_footer(host));
    let footer_key = if host.message_list().search.shown().is_some() { servers::FOOTER } else { older::FOOTER };
    let density = host.density();
    let rows_el = col()
        .key("message-rows")
        .w_full()
        .role("listbox")
        .multiselectable(true)
        .label(title(host).to_owned())
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            row_height(density),
            move |host: &H, i| match lines(host).get(i) {
                Some(Line::Header(period)) => Cow::Owned(lines::key(period)),
                Some(Line::Row(place)) => Cow::Owned(row::key(rows(host)[place])),
                None => Cow::Borrowed(footer_key),
            },
            move |host: &H, i| match lines(host).get(i) {
                Some(Line::Header(period)) => lines::header(period, &row_scheme.kit),
                Some(Line::Row(place)) => row::build(host, rows(host)[place], &row_scheme, now),
                None if host.message_list().search.shown().is_some() => servers::footer(host, &row_scheme),
                None => older::footer(host, &row_scheme),
            },
        )
        // Every header and message's row is as tall as it is known to be before it is built:
        // another density takes the rows out of view to their new height at once, the footer
        // measured.
        .virtual_row_heights(|host: &H, i| {
            lines(host).get(i).map(|line| match line {
                Line::Header(_) => HEADER_HEIGHT,
                Line::Row(_) => row_height(host.density()),
            })
        })
        .virtual_row_heights_version(density)
        .virtual_sticky_headers(laid_out.headers().to_vec())
        .reveal_selected(true)
        .virtual_selected_row(focus.as_deref())
        .on_visible_rows(|host: &mut H, visible| {
            let visible = lines(host).rows_among(visible);
            seen(host, visible);
            ask_excerpts(host);
            older::ask(host) | servers::ask_more(host)
        })
        .on_fully_visible_rows(|host: &mut H, whole| {
            let whole = lines(host).rows_among(whole);
            newer::in_view(host, whole)
        });

    col().key(scroll_key(host)).w_full().grow(1.0).min_h(0.0).px(space::SM).scroll(ScrollSpec::default()).child(rows_el)
}

/// What the rows' scroll is known by: a search's results', or the open scope's, and its tab's when
/// it shows one. Each list scrolls on its own.
fn scroll_key<H: MessageListHost>(host: &H) -> Cow<'static, str> {
    match host.message_list().search.shown() {
        Some(_) => Cow::Borrowed("message-scroll-search"),
        None => Cow::Owned(tabs::scroll_key(scope_key(host.scope()), tabs::filter(host).map(|(category, _)| category))),
    }
}

/// Moves the list by a key of its page ([`Paging`]), choosing nothing.
pub fn page<H: MessageListHost>(host: &H, by: Paging, tx: &mut Tx) {
    by.scroll(scroll_key(host), tx);
}

/// Chooses the row `by` rows down from what is chosen (up, when negative) on its own: ↓ and ↑.
/// See [`Choice::Step`]. Returns whether what is chosen changed.
pub fn step<H: MessageListHost>(host: &mut H, by: isize) -> bool {
    choose(host, Choice::Step(by))
}

/// Moves the end of the chosen run `by` rows: ⇧↓ and ⇧↑. Returns whether what is chosen changed.
pub fn extend<H: MessageListHost>(host: &mut H, by: isize) -> bool {
    choose(host, Choice::ExtendBy(by))
}

/// Chooses every row: ⌘A. Returns whether what is chosen changed.
pub fn choose_all<H: MessageListHost>(host: &mut H) -> bool {
    choose(host, Choice::All)
}

/// Closes the open message, or lets go of the chosen ones, keeping the list's place: Escape. See
/// [`Choice::Close`]. Returns whether what is chosen changed.
pub fn close<H: MessageListHost>(host: &mut H) -> bool {
    choose(host, Choice::Close)
}

/// Has the host choose by `event`, and says whether that changed what is chosen.
fn choose<H: MessageListHost>(host: &mut H, event: Choice) -> bool {
    let before = host.selection().clone();
    host.choose(event);
    *host.selection() != before
}

/// Carries `row` out of the list, with every chosen row when it is one of them, as a press on it
/// that travels does, and holds it there: the rows show faint in their places.
pub fn carry<H: MessageListHost>(host: &mut H, row: MessageId) {
    host.message_list_mut().carried = carrying::carried(host, row).0;
}

/// Puts typing in the search field, its text selected to type over, as ⌘F does.
pub fn focus_search<H: MessageListHost>(host: &mut H) {
    let field = &mut host.message_list_mut().field;
    field.focused = true;
    field.set_selection(0, field.text.len());
}

/// Searches for `input` as if it were typed into the field and Return pressed: the servers are
/// asked at once.
pub fn search_for<H: MessageListHost>(host: &mut H, input: &str) {
    host.message_list_mut().field = TextEdit::new(input);
    let text_revision = host.store().text_revision();
    run(host, Event::Typed { query: host.store().read_search(input), text_revision });
    servers::ask_now(host);
}

/// What the search field holds: empty while nothing is searched for.
pub fn searched<H: MessageListHost>(host: &H) -> &str {
    &host.message_list().field.text
}

/// Ends the search, emptying the field: the list shows the open scope again, and the servers
/// are searched no more.
pub fn end_search<H: MessageListHost>(host: &mut H) {
    host.message_list_mut().field.clear();
    let text_revision = host.store().text_revision();
    run(host, Event::Typed { query: SearchQuery::default(), text_revision });
    servers::stop(host);
}

/// Takes in the bodies found for `asked`. True when the list shows a search's results it didn't.
pub fn found<H: MessageListHost>(host: &mut H, asked: BodySearch, hits: BodyHits) -> bool {
    let finding = host.message_list().search.is_finding();
    run(host, Event::Found { asked, hits });
    finding && !host.message_list().search.is_finding()
}

/// Takes in the excerpts cut for `request`, one for each of its messages. True when a row shows
/// something else for it: an excerpt, or, where the body hasn't the words, the file that has them.
pub fn excerpts_cut<H: MessageListHost>(host: &mut H, request: ExcerptRequest, cut: Vec<Option<String>>) -> bool {
    let store = host.store();
    let has_files = |id: &MessageId| store.message(*id).is_some_and(Message::has_files);
    let shows = request.messages().iter().zip(&cut).any(|(id, excerpt)| excerpt.is_some() || has_files(id));
    host.message_list_mut().excerpts.cut(request, cut) && shows
}

/// Finds a search's words in bodies again when the store's text changed since they were found;
/// asks the servers for what the field holds once typing has paused by `now`, the window's clock,
/// and for more as the end of the list shows or comes near: older mail some server holds, or a
/// search's next pages. For after each change is passed on to whatever finds them. True when it
/// asked a server, which may have failed at once.
pub fn refresh<H: MessageListHost>(host: &mut H, now: f64) -> bool {
    let text_revision = host.store().text_revision();
    run(host, Event::Changed { text_revision });
    let asked = servers::poll(host, now);
    let dated = date(host);
    older::ask(host) | asked | dated
}

/// When the list next has something to do on its own, on the window's clock: ask the servers once
/// typing has paused.
pub fn next_due<H: MessageListHost>(host: &H) -> Option<f64> {
    host.message_list().servers_due
}

/// When the rows' dates next change on their own: as the day ends.
pub fn dates_due<H: MessageListHost>(host: &H) -> Option<Timestamp> {
    host.message_list().dates_until
}

/// Counts the rows' dates from the day it is now. True when that is another day than they last
/// counted from, so they show differently.
fn date<H: MessageListHost>(host: &mut H) -> bool {
    let until = format::day_end(format::now());
    host.message_list_mut().dates_until.replace(until).is_some_and(|was| was != until)
}

/// Whether everything the list asked of the host has come: a search's bodies, and the excerpts
/// of the rows on screen.
pub fn is_settled<H: MessageListHost>(host: &H) -> bool {
    let list = host.message_list();
    !list.search.is_finding() && list.excerpts.is_settled()
}

/// The field's text changed at `now`, the window's clock: searches for what it now says, and has
/// the servers asked for it once typing pauses.
fn typed<H: MessageListHost>(host: &mut H, now: f64) {
    let text_revision = host.store().text_revision();
    let query = host.store().read_search(&host.message_list().field.text);
    run(host, Event::Typed { query, text_revision });
    servers::typed(host, now);
}

/// The rows `visible` are on screen, in what the list shows now.
fn seen<H: MessageListHost>(host: &mut H, visible: Range<usize>) {
    let shown = list(host);
    let list = host.message_list_mut();
    list.visible = visible;
    list.seen_in = Some(shown);
}

/// Whether the list shows its end or comes near it: it is empty, or the rows last seen on screen,
/// in what it shows now, are near the end of the rows it holds now. Rows that came since count:
/// what was near the end of a few rows isn't near the end of the many a pass then brought.
fn near_end<H: MessageListHost>(host: &H) -> bool {
    let message_list = host.message_list();
    let count = rows(host).len();
    count == 0 || (message_list.seen_in == Some(list(host)) && message_list.visible.end + AHEAD >= count)
}

/// Moves the search on by `event`, has the host find what that asks, keeps what is chosen to the
/// rows now shown, and asks for the excerpts the rows on screen now show.
fn run<H: MessageListHost>(host: &mut H, event: Event) {
    let list = host.message_list_mut();
    let effect = search::step(&mut list.search, event);
    if matches!(list.search, Search::Off) {
        list.within = Within::default();
        list.trail = search::Trail::default();
        list.excerpts = Excerpts::default();
    }
    match effect {
        Effect::None => {}
        Effect::Find(asked) => host.find_in_bodies(asked),
    }
    host.choose(Choice::Relisted);
    ask_excerpts(host);
}

/// Searches `within`, from now on: the servers too.
fn search_within<H: MessageListHost>(host: &mut H, within: Within) {
    host.message_list_mut().within = within;
    host.choose(Choice::Relisted);
    ask_excerpts(host);
    servers::moved(host);
}

/// The addresses of the senders whose faces the rows on screen show, for the host to have their
/// logos ready ([`MessageListHost::logo`]).
pub fn faces<H: MessageListHost>(host: &H) -> Vec<&str> {
    let store = host.store();
    on_screen(host).into_iter().filter_map(|id| store.message(id)).map(|message| message.from.email.as_str()).collect()
}

/// The messages of the rows on screen, as the list last laid them out.
fn on_screen<H: MessageListHost>(host: &H) -> Vec<MessageId> {
    let ids = rows(host);
    let visible = &host.message_list().visible;
    // The rows on screen may run on to a footer row past the last message's.
    ids.get(visible.start.min(ids.len())..visible.end.min(ids.len())).unwrap_or_default().to_vec()
}

/// Asks for the excerpts of the rows on screen that haven't been asked for, while a search with
/// words to mark is shown.
fn ask_excerpts<H: MessageListHost>(host: &mut H) {
    let Some(found) = host.message_list().search.shown() else { return };
    let (marks, text) = (found.marks.clone(), found.found_at);
    if marks.body.is_empty() {
        return;
    }
    let on_screen = on_screen(host);
    if let Some(request) = host.message_list_mut().excerpts.ask(&marks.body, text, on_screen) {
        host.cut_excerpts(request);
    }
}

/// What a list with no rows says: that the search found nothing, or, in place of what the open
/// scope or the tab shown says, the older mail its servers hold.
fn empty<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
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

/// A scope as part of an element's key.
fn scope_key(scope: Scope) -> Cow<'static, str> {
    match scope {
        Scope::AllInboxes => Cow::Borrowed("all-inboxes"),
        Scope::AllSent => Cow::Borrowed("all-sent"),
        Scope::AllMail => Cow::Borrowed("all-mail"),
        Scope::Flagged => Cow::Borrowed("flagged"),
        Scope::Snoozed => Cow::Borrowed("snoozed"),
        Scope::Mailbox(id) => Cow::Owned(format!("mailbox-{}", id.0)),
    }
}
