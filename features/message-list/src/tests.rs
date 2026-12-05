use std::collections::{HashMap, HashSet};

use ore_core::search::{BodyIndex, BodyTexts, excerpt};
use ore_core::{Action, MailIntent, MailStore, MessageId, Scope, fixture};
use ore_ui::Theme;
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, Tx};

use super::*;

/// A host whose bodies are the demo's, held in memory; it answers what the list asks of it when
/// a test says, as an app's disk would.
struct Host {
    theme: Theme,
    store: MailStore,
    scope: Scope,
    selected: Option<MessageId>,
    list: MessageList,
    bodies: BodyTexts,
    texts: HashMap<MessageId, String>,
    finds: Vec<BodySearch>,
    excerpts: Vec<ExcerptRequest>,
}

impl MessageListHost for Host {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn scope(&self) -> Scope {
        self.scope
    }

    fn selected_message(&self) -> Option<MessageId> {
        self.selected
    }

    fn select_message(&mut self, message: MessageId, _: &mut Tx) {
        self.selected = Some(message);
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
}

fn host(scope: Scope) -> Host {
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
        selected: None,
        list: MessageList::default(),
        bodies,
        texts,
        finds: Vec::new(),
        excerpts: Vec::new(),
    }
}

impl Host {
    /// Answers every find asked, as the disk would.
    fn answer_finds(&mut self) {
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

    /// Cuts every excerpt asked, as the disk would.
    fn answer_excerpts(&mut self) {
        for request in std::mem::take(&mut self.excerpts) {
            let cut = request
                .messages()
                .iter()
                .map(|m| self.texts.get(m).and_then(|text| excerpt(request.words(), text)))
                .collect();
            excerpts_cut(self, request, cut);
        }
    }

    /// What the store's own search finds for `input`, with the bodies in hand.
    fn expected(&self, input: &str, area: Scope) -> Vec<MessageId> {
        let query = SearchQuery::parse(input);
        self.store.search(&query, area, format::now(), &TimeZone::system(), &self.bodies)
    }
}

#[test]
fn rows_follow_the_scope_and_the_store() {
    let mut host = host(Scope::AllInboxes);
    let inboxes = rows(&host);
    assert_eq!(*inboxes, host.store.messages_in(Scope::AllInboxes).into_owned());
    assert!(Rc::ptr_eq(&inboxes, &rows(&host)), "unchanged, the rows are reused");

    host.store.apply(&MailIntent::one(Action::Archive, inboxes[0])).unwrap();
    assert_eq!(rows(&host).len(), inboxes.len() - 1);
    host.scope = Scope::Flagged;
    assert_eq!(*rows(&host), host.store.messages_in(Scope::Flagged).into_owned());
}

#[test]
fn stepping_stops_at_either_end() {
    let mut host = host(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let ids = rows(&host);
    let mut tx = Tx::default();
    assert!(step(&mut host, -1, &mut tx));
    assert_eq!(host.selected, ids.last().copied(), "up from nothing selects the last");
    assert!(!step(&mut host, 1, &mut tx));
    assert!(step(&mut host, -5, &mut tx));
    assert_eq!(host.selected, ids.first().copied());
    assert!(!step(&mut host, -1, &mut tx));
}

#[test]
fn a_message_that_leaves_falls_back_on_the_row_below_or_above() {
    let host = host(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let ids = rows(&host);
    assert_eq!(neighbour(&host, ids[0]), Some(ids[1]));
    assert_eq!(neighbour(&host, ids[ids.len() - 1]), Some(ids[ids.len() - 2]));
    assert_eq!(neighbour(&host, MessageId(404)), None);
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
    assert_eq!(*rows(&host), results);
    assert_eq!(title(&host), "Search");
    assert!(is_settled(&host));
}

#[test]
fn a_search_looks_in_all_mail_or_only_the_open_scope() {
    let mut host = host(Scope::AllInboxes);
    search_for(&mut host, "lunch");
    host.answer_finds();
    let all_mail = host.expected("lunch", Scope::AllMail);
    assert_eq!(*rows(&host), all_mail);

    search_within(&mut host, Within::Scope);
    let inboxes = host.expected("lunch", Scope::AllInboxes);
    assert!(!inboxes.is_empty() && inboxes.len() < all_mail.len(), "{inboxes:?} of {all_mail:?}");
    assert_eq!(*rows(&host), inboxes);
    assert!(host.finds.is_empty(), "the bodies found stand wherever it looks");
}

#[test]
fn ending_the_search_shows_the_scope_again_and_looks_in_all_mail_next_time() {
    let mut host = host(Scope::AllInboxes);
    search_for(&mut host, "lunch");
    host.answer_finds();
    search_within(&mut host, Within::Scope);
    end_search(&mut host);
    assert_eq!(*rows(&host), host.store.messages_in(Scope::AllInboxes).into_owned());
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
    host.store.apply(&MailIntent::one(Action::MarkRead(false), first)).unwrap();
    refresh(&mut host);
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
    host.texts.insert(new, "Two new providers this week.".to_owned());
    host.bodies.insert(new, "Two new providers this week.");
    refresh(&mut host);
    assert_eq!(rows(&host).len(), before, "the results stand while it is found");
    host.answer_finds();
    assert_eq!(rows(&host).len(), before + 1);
    assert_eq!(rows(&host)[0], new);
}

#[test]
fn rows_on_screen_show_where_their_bodies_have_the_words() {
    let mut host = host(Scope::AllInboxes);
    search_for(&mut host, "providers");
    host.answer_finds();
    host.list.visible = 0..rows(&host).len();
    ask_excerpts(&mut host);
    let asked: Vec<MessageId> = host.excerpts.iter().flat_map(|r| r.messages().to_vec()).collect();
    assert_eq!(asked, *rows(&host));
    assert!(!is_settled(&host));

    host.answer_excerpts();
    assert!(is_settled(&host));
    let notes = rows(&host).iter().copied().find(|m| host.store.message(*m).unwrap().subject == "Notes from the sync");
    let notes = notes.expect("the sync notes have the word in their body");
    let shown = host.list.excerpts.get(&["providers".to_owned()], notes).expect("an excerpt");
    assert!(shown.starts_with('…') && shown.contains("Providers return raw"), "{shown}");

    ask_excerpts(&mut host);
    assert!(host.excerpts.is_empty(), "each asked for once");
}

// The field, in a window.

fn view_in_window(host: &Host, cx: &mut Cx<Host>) -> El {
    view(host, host.theme.scheme(cx.system_dark()))
}

fn window(scope: Scope) -> Runtime<Host> {
    let mut rt = Runtime::new(host(scope), view_in_window, (420.0, 700.0), Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(1.0 / 60.0);
}

fn texts(rt: &Runtime<Host>) -> Vec<String> {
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
    assert_eq!(rt.state.selected, rows(&rt.state).first().copied());
    assert!(!rt.state.list.field.focused, "keys move through the results");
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
