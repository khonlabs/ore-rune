use std::collections::{HashMap, HashSet};
use std::time::Duration;

use ore_core::search::{BodyIndex, BodyTexts, Field, excerpt};
use ore_core::server_search::{self, ServerHits};
use ore_core::{
    Action, MailIntent, MailStore, MessageId, NewMessage, Scope, Selection, ServerError, Timestamp, fixture, selection,
};
use ore_ui::{Contrast, PaneStyle, Theme};
use rune::{Cx, Env, Image, ImageCache, Key, KeyEvent, Mods, PhysicalInput, Runtime};

use super::*;

/// A host whose bodies are the demo's, held in memory; it answers what the list asks of it when
/// a test says, as an app's disk would.
pub(crate) struct Host {
    theme: Theme,
    pub(crate) store: MailStore,
    pub(crate) scope: Scope,
    pub(crate) selection: Selection,
    pub(crate) list: MessageList,
    bodies: BodyTexts,
    texts: HashMap<MessageId, String>,
    finds: Vec<BodySearch>,
    excerpts: Vec<ExcerptRequest>,
    /// The messages the context menu the list asked for is open on.
    menu: Vec<MessageId>,
    /// The row whose Snooze menu was asked for, and where.
    pub(crate) snooze_menu: Option<(MessageId, PointerPress)>,
    /// The drafts the list asked to be gone on with.
    edited: Vec<MessageId>,
    /// Whether the rows are conversations.
    pub(crate) conversations: bool,
    /// What a row's own buttons asked done, to which row, each time.
    pub(crate) acts: Vec<(MessageId, RowAct)>,
    /// How the open scope's older mail stands on its servers.
    older: OlderMail,
    /// Whether its servers are reading some of it.
    reading: bool,
    /// Since when all of the open scope's mail is here, while its servers hold more.
    read_to: Option<Timestamp>,
    /// Each time the list asked for older mail: whether the person asked again after a failure.
    loads: Vec<bool>,
    /// Whether an account is kept in step with a server, for a search to ask.
    pub(crate) can_search: bool,
    /// The search on the servers the list last asked for, which a test moves on.
    pub(crate) servers: Option<server_search::Search>,
    /// Each time the list asked the servers to search, what for; none to stop.
    pub(crate) searched: Vec<Option<(SearchQuery, Scope)>>,
    /// Each time the list asked for more results, whether it asked again after a failure.
    pub(crate) mores: Vec<bool>,
    /// The logos the host has, by the address of who writes from their company.
    logos: HashMap<String, Image>,
    /// What was let go on what takes mail beside the list ([`window_beside_taker`]), each time.
    pub(crate) taken: Vec<Vec<MessageId>>,
    /// The tabs over an inbox's rows: none unless a test keeps some.
    pub(crate) tabs: Tabs,
    /// What the list sorted into which tab, each time.
    pub(crate) sorted: Vec<(Vec<MessageId>, Category)>,
    /// How newer mail than the top of the list is brought to the person.
    pub(crate) newer_mail: Reveal,
    /// How much of its message each row shows.
    pub(crate) density: Density,
}

impl MessageListHost for Host {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn scope(&self) -> Scope {
        self.scope
    }

    fn selection(&self) -> &Selection {
        &self.selection
    }

    fn choose(&mut self, event: Choice) {
        let rows = chosen_rows(self);
        // No reader beside the list here to follow it.
        let _effect = selection::step(&mut self.selection, event, &rows);
    }

    fn open_menu(&mut self, row: MessageId, _: PointerPress) {
        self.menu = self.selection.menu_targets(row);
    }

    fn open_snooze_menu(&mut self, row: MessageId, at: PointerPress) {
        self.snooze_menu = Some((row, at));
    }

    fn menu_messages(&self) -> &[MessageId] {
        &self.menu
    }

    fn conversations(&self) -> bool {
        self.conversations
    }

    fn act(&mut self, row: MessageId, act: RowAct) {
        self.acts.push((row, act));
    }

    fn edit_draft(&mut self, message: MessageId) {
        self.edited.push(message);
    }

    fn message_list(&self) -> &MessageList {
        &self.list
    }

    fn message_list_mut(&mut self) -> &mut MessageList {
        &mut self.list
    }

    fn find_in_bodies(&mut self, search: BodySearch) {
        self.finds.push(search);
    }

    fn cut_excerpts(&mut self, request: ExcerptRequest) {
        self.excerpts.push(request);
    }

    fn older_mail(&self) -> OlderMail {
        self.older.clone()
    }

    fn load_older(&mut self, back_to: Option<Timestamp>) -> bool {
        let short = match (self.read_to, back_to) {
            (Some(read_to), Some(back_to)) => read_to > back_to,
            _ => true,
        };
        if self.older != OlderMail::Coming || self.reading || !short {
            return false;
        }
        self.loads.push(false);
        self.reading = true;
        true
    }

    fn retry_older(&mut self) {
        self.loads.push(true);
        self.older = OlderMail::Coming;
        self.reading = true;
    }

    fn can_search_servers(&self) -> bool {
        self.can_search
    }

    fn server_search(&self) -> Option<&server_search::Search> {
        self.servers.as_ref()
    }

    /// Asks both of the demo's accounts.
    fn search_servers(&mut self, search: Option<(SearchQuery, Scope)>) {
        self.searched.push(search.clone());
        let number = self.searched.len() as u64;
        self.servers = search.map(|(query, scope)| {
            server_search::Search::start(number, query, scope, [fixture::PERSONAL, fixture::WORK]).0
        });
    }

    fn more_results(&mut self, again: bool) {
        self.mores.push(again);
        if let Some(search) = &mut self.servers {
            let _asks = server_search::step(search, server_search::Event::More { again });
        }
    }

    fn logo(&self, email: &str) -> Option<&Image> {
        self.logos.get(email)
    }

    fn tabs(&self) -> Tabs {
        self.tabs
    }

    /// Sorts them in the store too, as the app's would.
    fn sort(&mut self, messages: &[MessageId], category: Category) {
        self.sorted.push((messages.to_vec(), category));
        let intent = MailIntent::new(Action::Sort(category), messages.iter().copied());
        self.store.apply(&intent, fixture::DAY0).unwrap();
    }

    fn newer_mail(&self) -> Reveal {
        self.newer_mail
    }

    fn density(&self) -> Density {
        self.density
    }
}

pub(crate) fn host(scope: Scope) -> Host {
    let mut store = fixture::demo();
    let mut bodies = BodyTexts::default();
    let mut texts = HashMap::new();
    for (message, body) in store.take_changes().bodies() {
        bodies.insert(message, &body.plain);
        texts.insert(message, body.plain.clone());
    }
    Host {
        theme: Theme::ore(),
        store,
        scope,
        selection: Selection::None,
        list: MessageList::default(),
        bodies,
        texts,
        finds: Vec::new(),
        excerpts: Vec::new(),
        menu: Vec::new(),
        snooze_menu: None,
        edited: Vec::new(),
        conversations: false,
        acts: Vec::new(),
        older: OlderMail::None,
        reading: false,
        read_to: None,
        loads: Vec::new(),
        can_search: false,
        servers: None,
        searched: Vec::new(),
        mores: Vec::new(),
        logos: HashMap::new(),
        taken: Vec::new(),
        tabs: Tabs::NONE,
        sorted: Vec::new(),
        newer_mail: Reveal::Button,
        density: Density::Full,
    }
}

impl Host {
    /// Keeps `body` as what `message` says, as the disk would.
    pub(crate) fn hold(&mut self, message: MessageId, body: &str) {
        self.bodies.insert(message, body);
        self.texts.insert(message, body.to_owned());
    }

    /// Answers every find asked, as the disk would.
    pub(crate) fn answer_finds(&mut self) {
        for asked in std::mem::take(&mut self.finds) {
            let mut hits = BodyHits::default();
            for needle in asked.needles() {
                let holding: HashSet<MessageId> =
                    self.texts.keys().copied().filter(|m| self.bodies.has(*m, needle)).collect();
                hits.insert(needle.clone(), holding);
            }
            found(self, asked, hits);
        }
    }

    /// Cuts every excerpt asked, as the disk would. True when a row shows something else for it.
    pub(crate) fn answer_excerpts(&mut self) -> bool {
        let mut shows = false;
        for request in std::mem::take(&mut self.excerpts) {
            let cut = request
                .messages()
                .iter()
                .map(|m| self.texts.get(m).and_then(|text| excerpt(request.words(), text)))
                .collect();
            shows |= excerpts_cut(self, request, cut);
        }
        shows
    }

    /// What the store's own search finds for `input`, with the bodies in hand.
    fn expected(&self, input: &str, area: Scope) -> Vec<MessageId> {
        let query = SearchQuery::parse(input);
        self.store.search(&query, area, format::now(), &format::zone(), &self.bodies, ServerHits::default())
    }
}

#[test]
fn rows_follow_the_scope_and_the_store() {
    let mut host = host(Scope::AllInboxes);
    let inboxes = rows(&host);
    assert_eq!(inboxes.rows(), host.store.messages_in(Scope::AllInboxes));
    assert!(Rc::ptr_eq(&inboxes, &rows(&host)), "unchanged, the rows are reused");

    host.store.apply(&MailIntent::one(Action::Archive, inboxes[0]), fixture::DAY0).unwrap();
    assert_eq!(rows(&host).len(), inboxes.len() - 1);
    host.scope = Scope::Flagged;
    assert_eq!(rows(&host).rows(), host.store.messages_in(Scope::Flagged));
}

#[test]
fn stepping_stops_at_either_end() {
    let mut host = host(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let ids = rows(&host);
    assert!(step(&mut host, -1));
    assert_eq!(host.selection.open(), ids.last().copied(), "up from nothing chooses the last");
    assert!(!step(&mut host, 1));
    assert!(step(&mut host, -5));
    assert_eq!(host.selection.open(), ids.first().copied());
    assert!(!step(&mut host, -1));
}

#[test]
fn shift_arrows_and_command_a_choose_several() {
    let mut host = host(Scope::AllInboxes);
    let ids = rows(&host);
    assert!(step(&mut host, 1));
    assert!(extend(&mut host, 1));
    assert!(extend(&mut host, 1));
    assert_eq!(host.selection.len(), 3);
    assert!((0..3).all(|i| host.selection.contains(ids[i])));
    assert_eq!(host.selection.focus(), Some(ids[2]), "the row in view follows the run's end");

    assert!(choose_all(&mut host));
    assert_eq!(host.selection.len(), ids.len());
    assert!(!choose_all(&mut host), "nothing more to choose");
}

// Search.

#[test]
fn a_search_shows_what_the_store_finds_once_bodies_are_found() {
    let mut host = host(Scope::AllInboxes);
    let inboxes = rows(&host);
    search_for(&mut host, "providers");
    assert_eq!(host.finds.len(), 1, "its word is found in bodies");
    assert_eq!(rows(&host), inboxes, "the inboxes stand until then");
    assert_eq!(title(&host), "All Inboxes");
    assert!(!is_settled(&host));

    host.answer_finds();
    let results = host.expected("providers", Scope::AllMail);
    assert!(results.len() >= 2, "found in bodies alone: {results:?}");
    assert_eq!(rows(&host).rows(), results);
    assert_eq!(title(&host), "Search");
    assert!(is_settled(&host));
}

#[test]
fn each_letter_typed_or_taken_back_shows_all_it_finds() {
    let mut host = host(Scope::AllInboxes);
    for input in
        ["lunch friday", "budget -plan", "from:ploy \"the plan\"", "plan OR lunch", "ประชุมทีม", "is:unread in:inbox"]
    {
        let ends = || input.char_indices().map(|(at, c)| at + c.len_utf8());
        for typed in ends().chain(ends().rev()).map(|end| &input[..end]) {
            search_for(&mut host, typed);
            host.answer_finds();
            if !SearchQuery::parse(typed).is_empty() {
                assert_eq!(rows(&host).rows(), host.expected(typed, Scope::AllMail), "{typed:?}");
            }
        }
    }

    // What came after a letter was typed is found by the next.
    search_for(&mut host, "budg");
    host.answer_finds();
    let subject = "Budget of the week".to_owned();
    let new =
        NewMessage { account: fixture::WORK, mailboxes: vec![fixture::WORK_INBOX], subject, ..NewMessage::default() };
    let came = host.store.ingest(new).unwrap();
    search_for(&mut host, "budge");
    host.answer_finds();
    assert!(rows(&host).contains(&came));
}

#[test]
fn a_search_looks_in_all_mail_or_only_the_open_scope() {
    let mut host = host(Scope::AllInboxes);
    search_for(&mut host, "lunch");
    host.answer_finds();
    let all_mail = host.expected("lunch", Scope::AllMail);
    assert_eq!(rows(&host).rows(), all_mail);

    search_within(&mut host, Within::Scope);
    let inboxes = host.expected("lunch", Scope::AllInboxes);
    assert!(!inboxes.is_empty() && inboxes.len() < all_mail.len(), "{inboxes:?} of {all_mail:?}");
    assert_eq!(rows(&host).rows(), inboxes);
    assert!(host.finds.is_empty(), "the bodies found stand wherever it looks");
}

#[test]
fn ending_the_search_shows_the_scope_again_and_looks_in_all_mail_next_time() {
    let mut host = host(Scope::AllInboxes);
    search_for(&mut host, "lunch");
    host.answer_finds();
    search_within(&mut host, Within::Scope);
    end_search(&mut host);
    assert_eq!(rows(&host).rows(), host.store.messages_in(Scope::AllInboxes));
    assert_eq!(host.list.field.text, "");
    assert_eq!(host.list.within, Within::AllMail);
    assert_eq!(title(&host), "All Inboxes");
}

#[test]
fn new_mail_is_searched_once_its_text_is_in() {
    let mut host = host(Scope::AllInboxes);
    search_for(&mut host, "providers");
    host.answer_finds();
    let before = rows(&host).len();

    // Read and flagged, no message's text changes: nothing is found again.
    let first = rows(&host)[0];
    host.store.apply(&MailIntent::one(Action::MarkRead(false), first), fixture::DAY0).unwrap();
    refresh(&mut host, 0.0);
    assert!(host.finds.is_empty());

    let new = host
        .store
        .ingest(ore_core::NewMessage {
            account: fixture::WORK,
            mailboxes: vec![fixture::WORK_INBOX],
            subject: "Weekly".to_owned(),
            preview: "Two new providers this week.".to_owned(),
            received: format::now(),
            ..ore_core::NewMessage::default()
        })
        .unwrap();
    host.hold(new, "Two new providers this week.");
    refresh(&mut host, 0.0);
    assert_eq!(rows(&host).len(), before, "the results stand while it is found");
    host.answer_finds();
    assert_eq!(rows(&host).len(), before + 1);
    assert_eq!(rows(&host)[0], new);
}

/// Has every row of the list be on screen, with no window to lay them out.
fn see_every_row(host: &mut Host) {
    host.list.seen = Some(Seen { list: list(host), top: 0.0, height: 100_000.0 });
}

#[test]
fn rows_on_screen_show_where_their_bodies_have_the_words() {
    let mut host = host(Scope::AllInboxes);
    search_for(&mut host, "providers");
    host.answer_finds();
    see_every_row(&mut host);
    ask_excerpts(&mut host);
    let asked: Vec<MessageId> = host.excerpts.iter().flat_map(|r| r.messages().to_vec()).collect();
    assert_eq!(asked, rows(&host).rows());
    assert!(!is_settled(&host));

    host.answer_excerpts();
    assert!(is_settled(&host));
    let notes = rows(&host).iter().copied().find(|m| host.store.message(*m).unwrap().subject == "Notes from the sync");
    let notes = notes.expect("the sync notes have the word in their body");
    let words = SearchQuery::parse("providers").shown_words(Field::Any);
    let excerpts::Round::Words(shown) = host.list.excerpts.get(&words, notes) else { panic!("an excerpt") };
    assert!(shown.starts_with('…') && shown.contains("Providers return raw"), "{shown}");

    ask_excerpts(&mut host);
    assert!(host.excerpts.is_empty(), "each asked for once");
}

#[test]
fn rows_are_drawn_again_for_a_file_to_name_and_not_for_nothing_found() {
    for (typed, redraws) in [("providers", true), ("invoice-2569", true), ("invitation", false)] {
        let mut host = host(Scope::AllInboxes);
        search_for(&mut host, typed);
        host.answer_finds();
        see_every_row(&mut host);
        ask_excerpts(&mut host);
        assert!(!host.excerpts.is_empty(), "{typed:?} finds mail");
        assert_eq!(host.answer_excerpts(), redraws, "{typed:?}");
    }
}

// The field, in a window.

fn view_in_window(host: &Host, cx: &mut Cx<Host>) -> El {
    view(host, host.theme.scheme(cx.system_dark(), Contrast::Standard, PaneStyle::Separate))
}

pub(crate) fn window(scope: Scope) -> Runtime<Host> {
    let mut rt = Runtime::new(host(scope), view_in_window, (420.0, 700.0), Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    rt
}

/// The key of what takes mail beside the list in [`window_beside_taker`].
pub(crate) const TAKER: &str = "taker";

/// The list, and beside it something that takes the mail let go on it, as another part of the
/// app's window would.
fn view_beside_taker(host: &Host, cx: &mut Cx<Host>) -> El {
    let taker = rune::el().key(TAKER).w(160.0).h_full().on_payload_drop_as(
        |host: &mut Host, carried: &ore_core::Carried, _: rune::PointerEvent, _: &mut rune::Tx| {
            host.taken.push(carried.0.clone());
        },
    );
    rune::row().w_full().h_full().child(col().w(420.0).h_full().child(view_in_window(host, cx))).child(taker)
}

pub(crate) fn window_beside_taker(scope: Scope) -> Runtime<Host> {
    let env = Env { system_dark: false, scale: 1.0 };
    let mut rt = Runtime::new(host(scope), view_beside_taker, (580.0, 700.0), env);
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(1.0 / 60.0);
}

pub(crate) fn texts(rt: &Runtime<Host>) -> Vec<String> {
    rt.elements().into_iter().filter(|element| !element.exiting).filter_map(|element| element.text).collect()
}

#[test]
fn typing_searches_and_escape_empties_the_field_then_leaves_it() {
    let mut rt = window(Scope::AllInboxes);
    rt.update(|s, _| focus_search(s));
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Text("lunch".to_owned()));
    assert_eq!(rt.state.list.field.text, "lunch");
    rt.update(|s, _| s.answer_finds());
    rt.frame(1.0 / 60.0);
    assert_eq!(title(&rt.state), "Search");
    assert!(texts(&rt).iter().any(|t| t == "Lunch on Friday?"));

    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.list.field.text, "");
    assert_eq!(rt.state.list.search, Search::Off);
    assert!(rt.state.list.field.focused, "still typing in the field");
    press(&mut rt, Key::Escape);
    assert!(!rt.state.list.field.focused, "empty, Escape leaves it");
}

#[test]
fn return_opens_the_first_result() {
    let mut rt = window(Scope::AllInboxes);
    rt.update(|s, _| focus_search(s));
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Text("providers".to_owned()));
    rt.update(|s, _| s.answer_finds());
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.selection.open(), rows(&rt.state).first().copied());
    assert!(!rt.state.list.field.focused, "keys move through the results");
}

#[test]
fn return_leaves_a_message_open_that_a_result_shows_the_conversation_of() {
    let mut rt = window(Scope::AllInboxes);
    rt.state.conversations = true;
    rt.update(|s, _| search_for(s, "providers"));
    rt.update(|s, _| s.answer_finds());
    let of = |row: &MessageId| rt.state.store.conversation_at(*row);
    let conversation = rows(&rt.state).iter().map(of).find(|messages| messages.len() > 1).expect("a conversation");
    let older = conversation[0];
    rt.update(|s, _| {
        s.selection = Selection::None;
        s.choose(Choice::Choose(older));
        focus_search(s);
    });
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.selection.open(), Some(older), "it is among the results, by its newest message");
}

#[test]
fn where_a_search_looks_is_offered_outside_all_mail() {
    let mut rt = window(Scope::Mailbox(fixture::DESIGN));
    assert!(!texts(&rt).iter().any(|t| t == "All Mail"), "no search, no choice");
    rt.update(|s, _| search_for(s, "design"));
    rt.update(|s, _| s.answer_finds());
    rt.frame(1.0 / 60.0);
    assert!(texts(&rt).iter().any(|t| t == "All Mail"));

    rt.update(|s, _| s.scope = Scope::AllMail);
    rt.frame(1.0 / 60.0);
    assert!(!texts(&rt).iter().any(|t| t == "All Mail"), "nothing to choose between");
}

#[test]
fn a_search_that_finds_nothing_says_so() {
    let mut rt = window(Scope::AllInboxes);
    rt.update(|s, _| search_for(s, "zzzqqq"));
    rt.update(|s, _| s.answer_finds());
    rt.frame(1.0 / 60.0);
    assert!(texts(&rt).iter().any(|t| t == "No Results"));
}

// Choosing rows with the pointer.

/// Clicks `message`'s row holding `mods`.
pub(crate) fn click_row(rt: &mut Runtime<Host>, message: MessageId, mods: Mods) {
    rt.physical_input(PhysicalInput::Modifiers(mods));
    rt.click(&row::key(message));
    rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    rt.frame(1.0 / 60.0);
}

fn fill(rt: &Runtime<Host>, message: MessageId) -> rune::Color {
    let key = row::key(message);
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(&key)).unwrap().fill
}

#[test]
fn command_and_shift_clicks_choose_several_rows() {
    let mut rt = window(Scope::AllInboxes);
    let ids = rows(&rt.state);
    let shift = Mods { shift: true, ..Mods::default() };
    let command = Mods { cmd: true, ..Mods::default() };

    click_row(&mut rt, ids[0], Mods::default());
    assert_eq!(rt.state.selection, Selection::One(ids[0]));
    click_row(&mut rt, ids[2], shift);
    assert_eq!(rt.state.selection.len(), 3, "the run from the first to the third");
    click_row(&mut rt, ids[1], command);
    assert_eq!(rt.state.selection.len(), 2);
    assert!(!rt.state.selection.contains(ids[1]), "⌘ took it out");

    let chosen = fill(&rt, ids[0]);
    assert_eq!(fill(&rt, ids[2]), chosen, "every chosen row shows it");
    assert_ne!(fill(&rt, ids[1]), chosen);

    click_row(&mut rt, ids[1], Mods::default());
    assert_eq!(rt.state.selection, Selection::One(ids[1]), "a plain click chooses one again");
}

#[test]
fn a_double_click_on_a_draft_goes_on_with_it() {
    let mut rt = window(Scope::Mailbox(fixture::PERSONAL_DRAFTS));
    let draft = rows(&rt.state)[0];
    click_row(&mut rt, draft, Mods::default());
    assert!(rt.state.edited.is_empty(), "one click chooses it");
    click_row(&mut rt, draft, Mods::default());
    assert_eq!(rt.state.edited, [draft]);
    assert_eq!(rt.state.selection, Selection::One(draft));

    let mut rt = window(Scope::AllInboxes);
    let message = rows(&rt.state)[0];
    click_row(&mut rt, message, Mods::default());
    click_row(&mut rt, message, Mods::default());
    assert!(rt.state.edited.is_empty(), "mail that came in is read where it is");
}

#[test]
fn a_search_keeps_several_chosen_rows_to_those_it_shows() {
    let mut host = host(Scope::AllInboxes);
    assert!(choose_all(&mut host));
    let inboxes = host.selection.clone();
    search_for(&mut host, "lunch");
    host.answer_finds();
    let found = rows(&host);
    let still: Vec<MessageId> = found.iter().copied().filter(|m| inboxes.contains(*m)).collect();
    assert!(!still.is_empty() && still.len() < inboxes.len());
    let mut kept: Vec<MessageId> = host.selection.messages().collect();
    kept.sort_unstable();
    let mut expected = still;
    expected.sort_unstable();
    assert_eq!(kept, expected, "the chosen rows the search shows, and none it doesn't");
}

/// A tab of the window taken up again may have rows chosen that left the list while another showed.
#[test]
fn rows_chosen_anew_are_kept_to_the_list_though_it_stands() {
    let mut host = host(Scope::AllInboxes);
    assert!(choose_all(&mut host));
    let inboxes = host.selection.clone();
    host.scope = Scope::Mailbox(fixture::WORK_INBOX);
    refresh(&mut host, 0.0);
    let kept = host.selection.clone();
    assert!(!kept.is_empty() && kept.len() < inboxes.len());

    host.selection = inboxes;
    refresh(&mut host, 0.0);
    assert!(kept.messages().eq(host.selection.messages()));
}

pub(crate) fn right_click_row(rt: &mut Runtime<Host>, message: MessageId) {
    let [x, y, w, h] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&row::key(message))).unwrap().rect;
    rt.secondary_down(x + w / 2.0, y + h / 2.0);
    rt.secondary_up(x + w / 2.0, y + h / 2.0);
    rt.frame(1.0 / 60.0);
}

#[test]
fn a_right_click_asks_for_the_rows_menu_and_chooses_nothing() {
    let mut rt = window(Scope::AllInboxes);
    let ids = rows(&rt.state);
    click_row(&mut rt, ids[0], Mods::default());
    right_click_row(&mut rt, ids[2]);
    assert_eq!(rt.state.menu, [ids[2]], "a row that isn't chosen: it alone");
    assert_eq!(rt.state.selection, Selection::One(ids[0]), "and what is chosen stays chosen");

    click_row(&mut rt, ids[1], Mods { shift: true, ..Mods::default() });
    right_click_row(&mut rt, ids[1]);
    let mut menu = rt.state.menu.clone();
    menu.sort_unstable();
    let mut chosen = ids[..2].to_vec();
    chosen.sort_unstable();
    assert_eq!(menu, chosen, "a chosen row: every chosen one");
}

// The heading.

#[test]
fn the_heading_names_the_list_and_counts_its_mail_and_how_much_of_it_is_unread() {
    let mut rt = window(Scope::AllInboxes);
    let (shown, unread) = (rows(&rt.state).len(), rt.state.store.unread_count(Scope::AllInboxes));
    assert!(unread > 0, "the demo's inboxes hold unread mail");
    assert_eq!(title(&rt.state), "All Inboxes");
    assert_eq!(count(&rt.state), format!("{unread} unread · {shown} messages"));

    // With all of it read, the count is of the mail alone.
    rt.update(|s, _| {
        let all = rows(s);
        s.store.apply(&MailIntent::new(Action::MarkRead(true), all.iter().copied()), Timestamp::UNIX_EPOCH).unwrap();
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(count(&rt.state), format!("{shown} messages"));
}

#[test]
fn by_conversation_the_heading_counts_conversations_and_those_unread() {
    let mut rt = window(Scope::Mailbox(ore_core::fixture::WORK_INBOX));
    rt.update(|s, _| {
        s.conversations = true;
        let listed = s.store.messages_in(Scope::Mailbox(ore_core::fixture::WORK_INBOX));
        s.store.apply(&MailIntent::new(Action::MarkRead(false), listed), Timestamp::UNIX_EPOCH).unwrap();
    });
    rt.frame(1.0 / 60.0);
    let shown = rows(&rt.state).len();
    assert_eq!(count(&rt.state), format!("{shown} unread · {shown} conversations"));
}

#[test]
fn the_heading_of_a_search_counts_what_it_found() {
    let mut rt = window(Scope::AllInboxes);
    rt.update(|s, _| search_for(s, "lunch"));
    rt.update(|s, _| s.answer_finds());
    rt.frame(1.0 / 60.0);
    let found = rows(&rt.state).len();
    assert_eq!(title(&rt.state), "Search");
    assert_eq!(count(&rt.state), if found == 1 { "1 result".to_owned() } else { format!("{found} results") });
}

#[test]
fn an_unread_row_says_so_by_name_and_a_read_one_does_not() {
    let rt = window(Scope::AllInboxes);
    let store = &rt.state.store;
    let named = |id: MessageId| {
        let key = format!("message-{}", id.0);
        let row = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key.as_str()));
        row.and_then(|row| row.label).unwrap_or_else(|| panic!("{key} is named"))
    };
    let on_screen: Vec<MessageId> = rows(&rt.state).iter().copied().take(4).collect();
    assert!(on_screen.iter().any(|&id| store.message(id).is_some_and(|message| !message.is_read())));
    for id in on_screen {
        let message = store.message(id).unwrap();
        assert_eq!(named(id).starts_with("Unread, "), !message.is_read(), "{:?}", named(id));
        assert!(named(id).contains(message.from.display_name()));
    }
}

// Faces.

/// What the face of `message`'s row is drawn on.
fn face_fill(rt: &Runtime<Host>, message: MessageId) -> rune::Color {
    let key = format!("message-{}-face", message.0);
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(&key)).unwrap().fill
}

#[test]
fn a_row_shows_its_senders_logo_where_the_host_has_one_and_initials_elsewhere() {
    let mut rt = window(Scope::AllMail);
    let ids = rows(&rt.state);
    let store = &rt.state.store;
    let sender = |id: MessageId| store.message(id).unwrap().from.email.clone();
    let on_screen: Vec<String> = faces(&rt.state).into_iter().map(str::to_owned).collect();
    assert!(!on_screen.is_empty() && on_screen.len() < ids.len(), "the rows on screen alone: {on_screen:?}");
    assert_eq!(on_screen[0], sender(ids[0]));
    let other = ids.iter().copied().find(|&id| sender(id) != sender(ids[0])).unwrap();
    let [initials, others] = [ids[0], other].map(|id| face_fill(&rt, id));

    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64"/></svg>"#;
    // Drawn once ready, which the image threads say by waking the window, a moment after
    // `Image::wait` sees it decoded.
    let (wake, woken) = std::sync::mpsc::channel();
    let logo = ImageCache::new(std::sync::Arc::new(move || wake.send(()).unwrap_or(()))).load(&svg[..]);
    woken.recv_timeout(std::time::Duration::from_secs(10)).expect("the logo decodes");
    assert!(logo.is_ready() && logo.error().is_none(), "the logo is ready to draw");
    let first = sender(ids[0]);
    rt.update(|s, _| {
        s.logos.insert(first, logo);
    });
    // Long enough for the disc's fill to turn.
    rt.frame(1.0);
    let ground = rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).logo_ground;
    assert_ne!(initials, ground, "their initials stood on a colour of their own");
    assert_eq!(face_fill(&rt, ids[0]), ground);
    assert_eq!(face_fill(&rt, other), others, "another sender's row keeps their initials");
}

// Older mail on the servers.

/// Whether the window shows the element keyed `key`.
pub(crate) fn has(rt: &Runtime<Host>, key: &str) -> bool {
    rt.elements().into_iter().any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

/// Where the window shows the element keyed `key`.
pub(crate) fn rect(rt: &Runtime<Host>, key: &str) -> [f32; 4] {
    let element = rt.elements().into_iter().find(|element| !element.exiting && element.key.as_deref() == Some(key));
    element.unwrap_or_else(|| panic!("{key} is on screen")).rect
}

/// The servers hold older mail of the open scope in `stands`, as an app's poll would hear.
fn older(rt: &mut Runtime<Host>, stands: OlderMail) {
    rt.update(|s, _| {
        s.older = stands;
        s.reading = false;
        refresh(s, 0.0);
    });
    rt.frame(1.0 / 60.0);
}

/// `count` more messages in the work account's Inbox, all older than the rest, a minute apart.
pub(crate) fn many_older(rt: &mut Runtime<Host>, count: usize) {
    rt.update(|s, _| {
        for n in 0..count {
            let new = NewMessage {
                account: fixture::WORK,
                mailboxes: vec![fixture::WORK_INBOX],
                subject: format!("Older {n}"),
                received: minutes(n),
                ..NewMessage::default()
            };
            s.store.ingest(new).unwrap();
        }
    });
}

/// When the older message `n` of [`many_older`] came: midway through a month, so that a few older still
/// come under its header too.
fn minutes(n: usize) -> Timestamp {
    "1970-01-15T00:00:00Z".parse::<Timestamp>().unwrap() + Duration::from_secs(60 * u64::try_from(n).unwrap())
}

#[test]
fn older_mail_is_asked_for_once_the_end_of_the_list_is_near_and_its_places_follow_the_last_row() {
    let mut rt = window(Scope::AllInboxes);
    assert!(!has(&rt, "message-older"), "no older mail, no places for it");

    older(&mut rt, OlderMail::Coming);
    assert_eq!(rt.state.loads, [false], "every row on screen: the end shows");
    let last = *rows(&rt.state).last().unwrap();
    assert!(rect(&rt, "message-older")[1] > rect(&rt, &row::key(last))[1], "under the last row");
    let height = rect(&rt, "message-older")[3];
    assert!((height - row_height(rt.state.density())).abs() < 0.5, "as tall as the row to come: {height}");

    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.loads, [false], "asked once while it is read");

    older(&mut rt, OlderMail::None);
    assert!(!has(&rt, "message-older"), "each server gave all it holds");
}

/// A list shorter than the screen is scrolled nowhere, however many rows come to it.
#[test]
fn rows_that_come_to_a_short_list_are_on_screen_at_once() {
    let mut rt = window(Scope::Flagged);
    let before = rows(&rt.state).len();
    assert_eq!(faces(&rt.state).len(), before, "all of them on screen");
    rt.update(|s, _| {
        let others: Vec<MessageId> = s.store.messages_in(Scope::AllInboxes).into_iter().take(3).collect();
        s.store.apply(&MailIntent::new(Action::Flag(true), others), Timestamp::UNIX_EPOCH).unwrap();
    });
    rt.frame(1.0 / 60.0);
    assert!(rows(&rt.state).len() > before);
    assert_eq!(faces(&rt.state).len(), rows(&rt.state).len(), "and those that came");
}

/// Its end seen while the list held a few rows, then many older ones came below them, as an
/// account's first pass brings them: the end is far from the rows on screen, and older mail waits
/// until it comes near.
#[test]
fn rows_that_came_since_the_end_was_seen_put_it_out_of_reach() {
    let mut rt = window(Scope::AllInboxes);
    many_older(&mut rt, 2 * older::LEAD);
    rt.update(|s, _| s.read_to = Some(minutes(0)));
    older(&mut rt, OlderMail::Coming);
    assert!(rt.state.loads.is_empty(), "the end is far below");
    assert_eq!(on_screen(&rt.state).unwrap().start, 0, "the rows on screen are the newest, at the top");
}

/// One account of several was read back less far than the rest: what it lacks lies among the rows.
#[test]
fn mail_missing_among_the_rows_is_asked_for_before_the_person_comes_to_it() {
    let mut rt = window(Scope::AllInboxes);
    many_older(&mut rt, 3 * older::LEAD);
    rt.update(|s, _| s.read_to = Some(minutes(older::LEAD)));
    older(&mut rt, OlderMail::Coming);
    assert!(rt.state.loads.is_empty(), "all of the first two hundred rows are here");

    rt.update(|s, tx| {
        let row = row::key(rows(s)[older::LEAD + 20]);
        tx.scroll_into_view(row);
    });
    rt.frame(1.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.loads, [false], "though the end is a hundred rows and more away");
}

/// Scrolled past the last row faster than the server answers, then the answer comes.
#[test]
fn mail_that_comes_takes_the_places_on_screen_and_moves_nothing() {
    let mut rt = window(Scope::AllInboxes);
    many_older(&mut rt, 60);
    older(&mut rt, OlderMail::Coming);
    for past in ["message-older", "message-older-20"] {
        rt.update(|_, tx| tx.scroll_into_view(past));
        rt.frame(1.0);
        rt.frame(1.0 / 60.0);
    }
    let place = rect(&rt, "message-older-15");
    let count = rows(&rt.state).len();

    // Older than every row there is, the last of them comes where the place was.
    rt.update(|s, _| {
        for n in 0..50 {
            let new = NewMessage {
                account: fixture::WORK,
                mailboxes: vec![fixture::WORK_INBOX],
                subject: format!("Oldest {n}"),
                received: minutes(0) - Duration::from_secs(n + 1),
                ..NewMessage::default()
            };
            s.store.ingest(new).unwrap();
        }
    });
    older(&mut rt, OlderMail::Coming);
    let came = rect(&rt, &row::key(rows(&rt.state)[count + 15]));
    assert_eq!(came, place, "the sixteenth row to come lies where its place did");
}

#[test]
fn older_mail_that_failed_says_why_and_is_asked_for_again_only_when_the_person_says() {
    let mut rt = window(Scope::AllInboxes);
    older(&mut rt, OlderMail::Failed(ServerError::Unavailable("The server can’t be reached.".to_owned())));
    assert!(rt.state.loads.is_empty(), "not of its own accord");
    assert!(texts(&rt).iter().any(|t| t == "Couldn’t load older messages. The server can’t be reached."));

    // At the end of the list, under more rows than the window shows at once.
    rt.wheel(210.0, 400.0, -1000.0);
    rt.frame(1.0);
    rt.click("message-older-again");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.loads, [true], "Try Again");
}

#[test]
fn a_search_asks_for_no_older_mail_and_shows_none_loading() {
    let mut rt = window(Scope::AllInboxes);
    rt.update(|s, _| search_for(s, "invoice"));
    rt.update(|s, _| s.answer_finds());
    older(&mut rt, OlderMail::Coming);
    assert!(rt.state.loads.is_empty());
    assert!(!has(&rt, "message-older"));

    rt.update(|s, _| end_search(s));
    older(&mut rt, OlderMail::Coming);
    assert_eq!(rt.state.loads, [false], "the scope again, its end in view");
}

#[test]
fn an_empty_list_whose_servers_hold_older_mail_waits_on_it_instead_of_saying_it_is_empty() {
    let mut rt = window(Scope::Mailbox(fixture::PERSONAL_JUNK));
    assert!(rows(&rt.state).is_empty());
    assert!(texts(&rt).iter().any(|t| t.ends_with("is empty")));

    older(&mut rt, OlderMail::Coming);
    assert_eq!(rt.state.loads, [false], "asked at once");
    assert!(has(&rt, "message-older"));
    assert!(!texts(&rt).iter().any(|t| t.ends_with("is empty")), "it isn't: its mail is on its way");

    older(&mut rt, OlderMail::Failed(ServerError::Unavailable("The server can’t be reached.".to_owned())));
    assert!(texts(&rt).iter().any(|t| t == "Couldn’t Load Messages"));
    assert!(texts(&rt).iter().any(|t| t == "The server can’t be reached."));
    rt.click("message-older-again");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.loads, [false, true]);
}

#[test]
fn rows_from_the_last_few_days_say_yesterday_and_the_weekday() {
    let mut rt = window(Scope::AllInboxes);
    let tomorrow = format::day_end(format::now());
    rt.update(|s, _| {
        for (subject, hours_before) in [("Noon yesterday", 36), ("Three days back", 84)] {
            let received = Timestamp::from_second(tomorrow.as_second() - hours_before * 3_600).unwrap();
            let new = NewMessage {
                account: fixture::WORK,
                mailboxes: vec![fixture::WORK_INBOX],
                subject: subject.to_owned(),
                received,
                ..NewMessage::default()
            };
            s.store.ingest(new).unwrap();
        }
    });
    rt.frame(1.0 / 60.0);
    let shown = texts(&rt);
    assert!(shown.iter().any(|text| text == "Yesterday"));
    let weekdays = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    assert!(shown.iter().any(|text| weekdays.contains(&text.as_str())));
}

#[test]
fn the_rows_dates_count_from_a_new_day_once_the_last_one_ends() {
    let mut host = host(Scope::AllInboxes);
    assert_eq!(dates_due(&host), None, "nothing counted yet");
    refresh(&mut host, 0.0);
    let until = host.list.dates_until.expect("counted from today");
    assert_eq!(until, format::day_end(format::now()));
    assert_eq!(dates_due(&host), Some(until), "woken as the day ends");
    assert!(!refresh(&mut host, 1.0), "the same day shows the same");

    // As though the day it counted from had ended.
    host.list.dates_until = Some(Timestamp::from_second(until.as_second() - 86_400).unwrap());
    assert!(refresh(&mut host, 2.0), "the rows show differently");
    assert_eq!(host.list.dates_until, Some(until));
}

// How the list moves.

/// The element keyed `key` as drawn, leaving or not.
fn drawn(rt: &Runtime<Host>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key))
}

#[test]
fn a_row_that_leaves_fades_out_and_the_rows_below_glide_up_into_its_place() {
    let mut rt = window(Scope::AllInboxes);
    let ids = rows(&rt.state);
    let (leaving, below) = (row::key(ids[0]), row::key(ids[1]));
    let (top, was) = (rect(&rt, &leaving)[1], rect(&rt, &below)[1]);

    rt.update(|host, _| {
        host.store.apply(&MailIntent::one(Action::Archive, ids[0]), fixture::DAY0).unwrap();
    });
    rt.frame(1.0 / 60.0);
    let fading = drawn(&rt, &leaving).expect("drawn while it leaves");
    assert!(fading.exiting && fading.opacity < 1.0, "it fades where it stood");
    rt.frame(0.15);
    let gliding = rect(&rt, &below)[1];
    assert!(top < gliding && gliding < was, "the row below is on its way up: {top} < {gliding} < {was}");
    rt.frame(1.0);
    assert_eq!(rect(&rt, &below)[1], top);
    assert!(drawn(&rt, &leaving).is_none());
}

#[test]
fn another_mailbox_crossfades_the_list() {
    let mut rt = window(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let scroll = |scope| format!("message-scroll-{}", scope_key(scope));
    let (from, to) = (scroll(Scope::Mailbox(fixture::PERSONAL_INBOX)), scroll(Scope::Mailbox(fixture::WORK_INBOX)));

    rt.update(|host, _| host.scope = Scope::Mailbox(fixture::WORK_INBOX));
    rt.frame(0.1);
    let (old, new) = (drawn(&rt, &from).expect("the old list, leaving"), drawn(&rt, &to).expect("the new one"));
    assert!(old.exiting && (0.0..1.0).contains(&old.opacity), "the old list fades out");
    assert!(!new.exiting && (0.0..1.0).contains(&new.opacity), "as the new one fades in");
    assert_eq!(old.rect, new.rect, "in the same place");
    rt.frame(1.0);
    assert!(drawn(&rt, &from).is_none());
    assert_eq!(drawn(&rt, &to).map(|list| list.opacity), Some(1.0));
}

#[test]
fn a_row_names_the_labels_it_wears_but_the_one_the_list_shows() {
    let named = |rt: &Runtime<Host>, id: MessageId| {
        let key = format!("message-{}", id.0);
        let row = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key.as_str()));
        row.and_then(|row| row.label).unwrap_or_default()
    };
    let rt = window(Scope::Mailbox(fixture::WORK_INBOX));
    let design = rt.state.store.messages_in(Scope::Mailbox(fixture::DESIGN))[0];
    assert!(named(&rt, design).ends_with(", labelled Design"), "{}", named(&rt, design));
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|text| text == "Design"), "the chip shows");

    let rt = window(Scope::Mailbox(fixture::DESIGN));
    assert!(!named(&rt, design).contains("labelled"), "the list shows Design: no chip says so again");
}

/// Gmail's chips are a conversation's: a label on one message of it, its reply in Sent even, shows.
#[test]
fn by_conversation_a_row_names_the_labels_of_every_message_of_it() {
    let mut rt = window(Scope::Mailbox(fixture::WORK_INBOX));
    let received = rt.state.store.messages_in(Scope::Mailbox(fixture::WORK_IMPORTANT))[0];
    let sent = rt.state.store.messages_in(Scope::Mailbox(fixture::WORK_SENT));
    let conversation = rt.state.store.conversation_at(received);
    let reply = *conversation.iter().find(|id| sent.contains(id)).expect("the person answered it");
    let on = Action::Labels { add: vec![fixture::RELEASE], remove: Vec::new() };
    rt.update(|s, _| {
        s.store.apply(&MailIntent::one(on, reply), Timestamp::UNIX_EPOCH).unwrap();
    });
    let named = |rt: &mut Runtime<Host>, conversations| {
        rt.update(|s, _| s.conversations = conversations);
        rt.frame(1.0 / 60.0);
        let keys: Vec<String> = conversation.iter().map(|id| format!("message-{}", id.0)).collect();
        let rows = rt.elements().into_iter().filter(|e| e.key.as_ref().is_some_and(|key| keys.contains(key)));
        let names: Vec<String> = rows.filter_map(|row| row.label).collect();
        assert!(!names.is_empty(), "the Inbox lists it");
        names.iter().any(|name| name.contains("labelled") && name.contains("Release"))
    };
    assert!(!named(&mut rt, false), "a message's row names its own");
    assert!(named(&mut rt, true));
}
