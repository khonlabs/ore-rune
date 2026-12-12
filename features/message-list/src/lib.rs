//! The message list: what the open scope shows, newest first, or what a search finds, laid out
//! as the host says ([`Layout`]): a board of cards while nothing is read, a queue of rows beside
//! the stage a message is read on. Either is virtualised (only what is on screen is built,
//! however long the list), and each message is led by its sender's face: the logo of the company they write from where the host has one
//! ([`MessageListHost::logo`], for those on screen: [`faces`]), else their initials. Rows are chosen
//! as in the system's lists: a click chooses one, ⌘-click adds or takes out one, ⇧-click runs from
//! the last chosen; [`step`], [`extend`] and [`choose_all`] do the same from the keyboard. Each
//! goes to [`MessageListHost::choose`] as a [`selection::Event`], and the list keeps several chosen
//! rows to the ones it shows. A secondary press on a row (right-click, ⌃-click, the Menu key)
//! asks the host for its context menu ([`MessageListHost::open_menu`]), and the rows the menu acts
//! on show outlined while it is open. A press on a row that travels carries it out of the list,
//! with every chosen row when it is one of them, for what in the window takes mail let go on it
//! ([`carrying`]).
//!
//! The search field ([`search_field`]), which the host puts among the window's commands, takes
//! Gmail's operators ([`SearchQuery`]). Words a search looks
//! for in bodies are found by the host off the UI thread ([`MessageListHost::find_in_bodies`],
//! answered with [`found`]), and each result on screen shows where in its body it has them
//! ([`MessageListHost::cut_excerpts`], answered with [`excerpts_cut`]).
//!
//! A search looks on the servers too, for mail a sync never brought in: once typing pauses on a
//! query worth a server's time, or at once on Return ([`MessageListHost::search_servers`]). Their
//! hits join the results as they come, and further pages are asked for as the end of the results
//! comes near ([`MessageListHost::more_results`]).
//!
//! The board is the host's to take away while a message is read on the stage: shown again, it
//! is where the person left it ([`board`]).
//!
//! Under the last row, older mail than the list shows is asked for from the servers that hold it
//! as the end of the list comes near ([`MessageListHost::load_older`]), and shows loading or why it
//! couldn't be had ([`OlderMail`]).

#![forbid(unsafe_code)]

mod board;
mod card;
mod carrying;
mod excerpts;
mod field;
mod motion;
mod older;
mod row;
mod search;
mod servers;

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::ops::Range;
use std::rc::Rc;

use ore_core::search::BodyHits;
use ore_core::selection::Event as Choice;
use ore_core::server_search;
use ore_core::{MailStore, MailboxRole, MessageId, Scope, SearchQuery, Selection, Timestamp};
use ore_ui::{Scheme, display, format, space, widgets};
use row::Shape;
use rune::{El, GrowthSpec, Image, PointerPress, ScrollSpec, Selector, TextEdit, TextStyle, col, el, row, text};

pub use excerpts::ExcerptRequest;
use excerpts::Excerpts;
pub use motion::{Shown, shown};
pub use older::OlderMail;
pub use search::BodySearch;
use search::{Effect, Event, Search};

/// A row's height: three lines of text and their padding, on the 8 pt grid.
pub const ROW_HEIGHT: f32 = 10.0 * space::GRID;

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
    /// The messages a context menu is open on: their rows show outlined.
    fn menu_messages(&self) -> &[MessageId];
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
}

/// The list's own state.
#[derive(Default)]
pub struct MessageList {
    /// The rows shown, kept until what they come from changes.
    rows: Selector<Vec<MessageId>>,
    /// What the search field holds.
    field: TextEdit,
    search: Search,
    /// Where a search looks; back to All Mail when the search ends.
    within: Within,
    excerpts: Excerpts,
    /// The rows on screen, by index, as they were last seen.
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
    /// Where the board stands, for when the host shows it again.
    board: board::Place,
}

/// Which list shows. Each scrolls on its own, and another crossfades in: the end seen of one is
/// not the end of the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    /// The open scope's mail.
    Scope(Scope),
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

    /// Which list shows, with `scope` open.
    fn list(&self, scope: Scope) -> List {
        match self.search.shown() {
            Some(_) => List::Search,
            None => List::Scope(scope),
        }
    }
}

/// What the rows come from, to know them by.
#[derive(Hash)]
enum Listing<'a> {
    Scope(Scope),
    Search { query: &'a SearchQuery, found_at: Option<u64>, area: Scope, servers: Option<ServersFound> },
}

/// How far the servers' search for what the list shows has got, to know its rows by: its
/// number, how many hits it found, and how far back its pages reached.
type ServersFound = (u64, usize, Option<Timestamp>);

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
            let servers = servers::shown(host);
            let progress = servers.map(|search| (search.number(), search.hits().len(), search.frontier()));
            let listing = Listing::Search { query: &found.query, found_at: found.found_at, area, servers: progress };
            list.rows.get_or_compute((listing, store.revision()), || {
                let hits = servers.map(server_search::Search::server_hits).unwrap_or_default();
                store.search(&found.query, area, format::now(), &format::zone(), &*found.hits, hits)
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

/// How the list lays out what it shows.
pub enum Layout {
    /// A board: every message a card, side by side in as many columns as the page has room for,
    /// under `lead`, what the host heads the page with. One page scrolls them together.
    Board { lead: Option<El> },
    /// A queue: a row to a message, in the one column beside the stage a message is read on.
    Queue,
}

/// How tall what an empty board says is: the board has no height of its own to centre it in.
const EMPTY_BOARD: f32 = 40.0 * space::GRID;

pub fn view<H: MessageListHost>(host: &H, scheme: &Scheme, layout: Layout) -> El {
    let pane = col().key("message-list").w_full().h_full().min_h(0.0);
    match layout {
        Layout::Queue => pane.child(queue_heading(host, scheme)).child(match entries(host, scheme, Shape::Row) {
            Listed::Entries(rows) => scroller(scroller_key(host, "message-scroll")).px(space::SM).child(rows),
            Listed::Nothing(says) => says,
        }),
        Layout::Board { lead } => {
            let shown = match entries(host, scheme, Shape::Card) {
                Listed::Entries(cards) => cards,
                Listed::Nothing(says) => el().w_full().h(EMPTY_BOARD).child(says),
            };
            let board = col().w_full().gap(space::MD).child(board_heading(host, scheme)).child(shown);
            let page =
                col().w_full().px(space::LG).pt(space::SM).pb(space::XL).gap(space::LG).children(lead).child(board);
            let key = scroller_key(host, "message-board");
            pane.child(board::keeping_place(host, key.clone(), scroller(key)).child(page))
        }
    }
}

/// The search field on its own, as wide as the host makes it: Escape empties it and then leaves
/// it, Return asks the servers at once and goes to the results.
pub fn search_field<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
    field::view(host, scheme)
}

/// The key of what scrolls the list, after `name` and what the list shows. A list scrolls on its
/// own: another scope, or starting or ending a search, starts at the top.
fn scroller_key<H: MessageListHost>(host: &H, name: &str) -> String {
    match host.message_list().search.shown() {
        Some(_) => format!("{name}-search"),
        None => format!("{name}-{}", scope_key(host.scope())),
    }
}

/// What scrolls the list, keyed `key`.
fn scroller(key: String) -> El {
    col().key(key).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default())
}

/// What the list shows, named in `style`: the title of its pane.
fn named<H: MessageListHost>(host: &H, style: TextStyle, scheme: &Scheme) -> El {
    text(title(host).to_owned())
        .key("message-list-title")
        .font(style)
        .color(scheme.kit.c.text_base)
        .truncate()
        .role("heading")
}

/// How much of it there is, and how much of that is unread.
fn counted<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
    text(count(host)).key("message-list-count").font(scheme.kit.ty.small).color(scheme.kit.c.text_muted).truncate()
}

/// The heading over the queue's rows, on one line: the rows are what the queue is for. Then
/// where a search looks.
fn queue_heading<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let heading = row()
        .key("message-list-heading")
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(named(host, display::heading(k), scheme).grow(1.0).min_w(0.0))
        .child(counted(host, scheme).shrink());
    col()
        .w_full()
        .px(space::MD)
        .pt(space::MD)
        .pb(space::SM)
        .gap(space::SM)
        .child(heading)
        .children(field::within_choice(host, k))
}

/// The heading over the board's cards, its title over its count, where a search looks across
/// from it.
fn board_heading<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
    let heading = col()
        .key("message-list-heading")
        .grow(1.0)
        .min_w(0.0)
        .child(named(host, display::title(&scheme.kit), scheme))
        .child(counted(host, scheme));
    row().w_full().gap(space::MD).items_end().child(heading).children(field::within_choice(host, &scheme.kit))
}

/// How many messages the list shows, and how many of the open scope's are unread: "2 unread · 9
/// messages".
fn count<H: MessageListHost>(host: &H) -> String {
    let shown = rows(host).len();
    if host.message_list().search.shown().is_some() {
        return format!("{shown} {}", if shown == 1 { "result" } else { "results" });
    }
    let messages = format!("{shown} {}", if shown == 1 { "message" } else { "messages" });
    match host.store().unread_count(host.scope()) {
        0 => messages,
        unread => format!("{unread} unread · {messages}"),
    }
}

/// What the list has to show: its messages, or what it says of having none.
enum Listed {
    Entries(El),
    Nothing(El),
}

/// The messages as `shape` shows them, or what an empty list says.
fn entries<H: MessageListHost>(host: &H, scheme: &Scheme, shape: Shape) -> Listed {
    let k = &scheme.kit;
    let store = host.store();
    let scope = host.scope();
    let list = host.message_list();
    let ids = rows(host);
    if ids.is_empty() {
        // Older mail the servers hold stands in for what an empty scope says.
        if list.search.shown().is_none()
            && let Some(older) = older::empty(host, scheme)
        {
            return Listed::Nothing(older);
        }
        let says = match list.search.shown() {
            Some(found) => servers::empty(host, scheme, no_results_detail(host, &found.query)),
            None => widgets::empty_state(k, &format!("{} is empty", store.title(scope)), empty_detail(store, scope)),
        };
        return Listed::Nothing(says.key("message-list-empty"));
    }

    // The message in view: the open one, or the end of the run ⇧ last drew.
    let focus = host.selection().focus().filter(|id| ids.contains(id)).map(row::key);
    let row_scheme = Rc::new(scheme.clone());
    let now = format::now();
    // While the servers hold older mail, or have something to say of a search, a footer follows
    // the last message.
    let footer = older::has_footer(host) || servers::has_footer(host);
    let count = ids.len() + usize::from(footer);
    let footer_key = if list.search.shown().is_some() { servers::FOOTER } else { older::FOOTER };
    let key = keyed(move |host: &H, i| match rows(host).get(i) {
        Some(id) => Cow::Owned(row::key(*id)),
        None => Cow::Borrowed(footer_key),
    });
    let build = move |host: &H, i| match rows(host).get(i) {
        Some(_) => row::build(host, i, shape, &row_scheme, now),
        None if host.message_list().search.shown().is_some() => servers::footer(host, &row_scheme),
        None => older::footer(host, &row_scheme),
    };
    let list = col().key(ROWS).w_full().role("listbox").multiselectable(true).label(title(host).to_owned());
    let list = match shape {
        Shape::Row => list.growth(GrowthSpec::default()).virtual_rows(count, ROW_HEIGHT, key, build),
        Shape::Card => {
            // As wide as the board was last laid out: the cards share it.
            let (columns, width) = card::columns(rune::memo::layout_with(ROWS, |rect| rect[2]));
            list.gap(card::GAP)
                .virtual_grid(count, (width, card::HEIGHT), key, build)
                .virtual_grid_cols(columns)
                // The footer runs under every column.
                .virtual_grid_full_rows(footer.then_some(ids.len()))
        }
    };
    let list =
        list.reveal_selected(true).virtual_selected_row(focus.as_deref()).on_visible_rows(|host: &mut H, visible| {
            seen(host, visible);
            ask_excerpts(host);
            older::ask(host) | servers::ask_more(host)
        });
    Listed::Entries(list)
}

/// A closure that keys the list's entries, borrowing from the host as either virtual layout asks.
fn keyed<H, F: for<'a> Fn(&'a H, usize) -> Cow<'a, str>>(key: F) -> F {
    key
}

/// The key of what holds the list's messages.
const ROWS: &str = "message-rows";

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
    host.message_list_mut().carried = host.selection().carried(row).0;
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
    run(host, Event::Typed { query: SearchQuery::parse(input), text_revision });
    servers::ask_now(host);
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
/// one it didn't.
pub fn excerpts_cut<H: MessageListHost>(host: &mut H, request: ExcerptRequest, cut: Vec<Option<String>>) -> bool {
    host.message_list_mut().excerpts.cut(request, cut)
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

/// When the rows' dates next change on their own, on the window's clock `now`: as the day ends.
pub fn dates_due<H: MessageListHost>(host: &H, now: f64) -> Option<f64> {
    let until = host.message_list().dates_until?;
    Some(now + format::now().duration_until(until).as_secs_f64().max(0.0))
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
    let query = SearchQuery::parse(&host.message_list().field.text);
    run(host, Event::Typed { query, text_revision });
    servers::typed(host, now);
}

/// The rows `visible` are on screen, in what the list shows now.
fn seen<H: MessageListHost>(host: &mut H, visible: Range<usize>) {
    let shown = host.message_list().list(host.scope());
    let list = host.message_list_mut();
    list.visible = visible;
    list.seen_in = Some(shown);
}

/// Whether the list shows its end or comes near it: it is empty, or the rows last seen on screen,
/// in what it shows now, are near the end of the rows it holds now. Rows that came since count:
/// what was near the end of a few rows isn't near the end of the many a pass then brought.
fn near_end<H: MessageListHost>(host: &H) -> bool {
    let list = host.message_list();
    let count = rows(host).len();
    count == 0 || (list.seen_in == Some(list.list(host.scope())) && list.visible.end + AHEAD >= count)
}

/// Moves the search on by `event`, has the host find what that asks, keeps what is chosen to the
/// rows now shown, and asks for the excerpts the rows on screen now show.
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
    let Some(marks) = host.message_list().search.shown().map(|found| found.marks.clone()) else { return };
    if marks.body.is_empty() {
        return;
    }
    let on_screen = on_screen(host);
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
