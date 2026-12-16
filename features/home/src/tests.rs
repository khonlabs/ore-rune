use ore_core::fixture;
use ore_ui::{Contrast, Theme};
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::asking::{Asking, Suggestion};

pub(crate) struct Host {
    theme: Theme,
    pub(crate) store: MailStore,
    home: Home,
    offer: Offer,
    tabs: Vec<MessageId>,
    recents: Vec<MessageId>,
    /// What was asked, with what it was about.
    asked: Vec<(String, Vec<Source>)>,
    searched: Vec<String>,
    opened: Vec<MessageId>,
    shown: Vec<Scope>,
    begun: Vec<(Quick, Vec<Source>)>,
    followed_up: Vec<MessageId>,
    /// Whether the system lets the app start its dictation, and how often it was asked to.
    dictates: bool,
    dictated: usize,
}

impl HomeHost for Host {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn home(&self) -> &Home {
        &self.home
    }

    fn home_mut(&mut self) -> &mut Home {
        &mut self.home
    }

    fn offer(&self) -> Offer {
        self.offer
    }

    fn dictate(&mut self) -> bool {
        self.dictated += usize::from(self.dictates);
        self.dictates
    }

    fn tabs(&self) -> Vec<MessageId> {
        self.tabs.clone()
    }

    fn recents(&self) -> &[MessageId] {
        &self.recents
    }

    fn logo(&self, _: &str) -> Option<&Image> {
        None
    }

    fn ask(&mut self, question: &str, about: Vec<Source>) {
        self.asked.push((question.to_owned(), about));
    }

    fn search(&mut self, words: &str) {
        self.searched.push(words.to_owned());
    }

    fn open(&mut self, message: MessageId) {
        self.opened.push(message);
    }

    fn show(&mut self, scope: Scope) {
        self.shown.push(scope);
    }

    fn begin(&mut self, quick: Quick, about: Vec<Source>) {
        self.begun.push((quick, about));
    }

    fn follow_up(&mut self, message: MessageId, _: Timestamp, _: &mut Tx) {
        self.followed_up.push(message);
    }
}

pub(crate) fn host(offer: Offer) -> Host {
    Host {
        theme: Theme::ore(),
        store: fixture::demo(),
        home: Home::default(),
        offer,
        tabs: Vec::new(),
        recents: Vec::new(),
        asked: Vec::new(),
        searched: Vec::new(),
        opened: Vec::new(),
        shown: Vec::new(),
        begun: Vec::new(),
        followed_up: Vec::new(),
        dictates: false,
        dictated: 0,
    }
}

/// What the field offers once `typed` is typed there.
pub(crate) fn offered(host: &mut Host, typed: &str) -> Vec<Suggestion> {
    type_in(host, typed);
    match &host.home.asking {
        Asking::Idle => Vec::new(),
        Asking::Offering { offered, .. } => offered.clone(),
    }
}

fn draw(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(true, Contrast::Standard);
    let mut layer = Vec::new();
    let page = super::view(host, scheme, &mut layer);
    rune_kit::root(page, layer)
}

fn window(host: Host) -> Runtime<Host> {
    let mut rt = Runtime::new(host, draw, (900.0, 760.0), Env { system_dark: true, scale: 1.0 });
    rt.update(|host, _| focus(host));
    rest(&mut rt);
    rt
}

fn rest(rt: &mut Runtime<Host>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn press(rt: &mut Runtime<Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rest(rt);
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    rt.click(key);
    rest(rt);
}

/// The first message of the personal Inbox, and the first of Work's.
fn two(host: &Host) -> (MessageId, MessageId) {
    let first = |inbox| host.store.messages_in(Scope::Mailbox(inbox))[0];
    (first(fixture::PERSONAL_INBOX), first(fixture::WORK_INBOX))
}

#[test]
fn a_question_typed_and_returned_is_asked_and_the_field_is_empty_for_the_next() {
    let mut rt = window(host(Offer::Ready));
    press(&mut rt, Key::Text("When is lunch?".to_owned()));
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.asked, [("When is lunch?".to_owned(), Vec::new())]);
    assert!(rt.state.searched.is_empty());
    assert_eq!(rt.state.home.field.text, "");
    assert!(rt.state.home.asking.is_idle());
}

#[test]
fn the_arrow_goes_on_to_searching_for_the_same_words() {
    let mut rt = window(host(Offer::Ready));
    press(&mut rt, Key::Text("lunch".to_owned()));
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.searched, ["lunch"]);
    assert!(rt.state.asked.is_empty());
}

#[test]
fn without_the_assistant_home_searches_and_offers_nothing_that_needs_it() {
    let mut rt = window(host(Offer::Off));
    for needs in ["home-chat", "home-autopilot", "home-add"] {
        assert!(rt.find(needs).is_none(), "{needs} is the assistant's");
    }
    for stays in ["home-compose", "home-note", "home-schedule"] {
        assert!(rt.find(stays).is_some(), "{stays} needs none");
    }
    press(&mut rt, Key::Text("lunch".to_owned()));
    click(&mut rt, "home-send");
    assert_eq!(rt.state.searched, ["lunch"]);
}

#[test]
fn asking_before_the_assistant_is_set_up_keeps_what_was_typed() {
    let mut rt = window(host(Offer::Unready));
    press(&mut rt, Key::Text("When is lunch?".to_owned()));
    click(&mut rt, "home-send");
    assert_eq!(rt.state.asked.len(), 1, "the host has it set up");
    assert_eq!(rt.state.home.field.text, "When is lunch?", "to ask once it is");
}

#[test]
fn escape_empties_the_field_and_then_leaves_it() {
    let mut rt = window(host(Offer::Ready));
    press(&mut rt, Key::Text("lunch".to_owned()));
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.home.field.text, "");
    assert!(rt.state.home.field.focused);
    press(&mut rt, Key::Escape);
    assert!(!rt.state.home.field.focused);
}

#[test]
fn the_arrows_move_among_the_lines_of_a_question_of_several() {
    let mut rt = window(host(Offer::Ready));
    rt.update(|host, _| type_in(host, "First\nsecond"));
    rest(&mut rt);
    press(&mut rt, Key::Up);
    assert!(matches!(rt.state.home.asking, Asking::Offering { active: 0, .. }), "the caret's, not the list's");
}

#[test]
fn a_conversation_added_goes_with_the_question_and_turns_what_there_is_to_begin_to_it() {
    let mut app = host(Offer::Ready);
    let (personal, _) = two(&app);
    app.tabs = vec![personal];
    let mut rt = window(app);
    assert!(rt.find("home-chat").is_some() && rt.find("home-summarize").is_none());

    click(&mut rt, "home-add");
    click(&mut rt, "home-add-0");
    assert_eq!(rt.state.home.attached, [Source::Conversation(personal)]);
    assert!(rt.find("home-chat").is_none() && rt.find("home-summarize").is_some());

    click(&mut rt, "home-reply");
    assert_eq!(rt.state.begun, [(Quick::Reply, vec![Source::Conversation(personal)])]);
    assert!(rt.state.home.attached.is_empty(), "it went along");
}

#[test]
fn what_is_added_is_offered_no_more_and_its_chip_takes_it_out_again() {
    let mut app = host(Offer::Ready);
    let (personal, work) = two(&app);
    app.tabs = vec![personal];
    app.recents = vec![personal, work];
    let mut rt = window(app);
    rt.update(|host, _| attach(host, personal));
    rest(&mut rt);
    rt.update(|host, _| attach(host, personal));
    assert_eq!(rt.state.home.attached.len(), 1, "once");

    click(&mut rt, "home-add");
    click(&mut rt, "home-add-0");
    assert_eq!(rt.state.home.attached.get(1), Some(&Source::Conversation(work)), "the one not added yet");

    click(&mut rt, "home-attached-0-remove");
    assert_eq!(rt.state.home.attached, [Source::Conversation(work)]);
}

#[test]
fn follow_up_asks_when_and_takes_the_conversation_out() {
    let mut app = host(Offer::Ready);
    let (personal, _) = two(&app);
    focus(&mut app);
    let mut rt = window(app);
    rt.update(|host, _| attach(host, personal));
    rest(&mut rt);
    click(&mut rt, "home-follow-up");
    assert!(rt.state.followed_up.is_empty(), "it asks when first");
    click(&mut rt, "home-follow-up-0");
    assert_eq!(rt.state.followed_up, [personal]);
    assert!(rt.state.home.attached.is_empty());
}

#[test]
fn typing_takes_the_place_of_what_there_is_to_begin() {
    let mut rt = window(host(Offer::Ready));
    assert!(rt.find("home-quick").is_some());
    press(&mut rt, Key::Text("flagged".to_owned()));
    assert!(rt.find("home-quick").is_none() && rt.find("home-suggestions").is_some());
    let at = match &rt.state.home.asking {
        Asking::Offering { offered, .. } => {
            offered.iter().position(|suggestion| *suggestion == Suggestion::Mailbox(Scope::Flagged))
        }
        Asking::Idle => None,
    };
    click(&mut rt, &format!("home-suggestion-{}", at.expect("Flagged is offered by its name")));
    assert_eq!(rt.state.shown, [Scope::Flagged]);
}

#[test]
fn the_microphone_has_the_system_listen_or_says_how_the_person_does() {
    for dictates in [true, false] {
        let mut host = host(Offer::Ready);
        host.dictates = dictates;
        let mut rt = window(host);
        rt.click("home-dictate");
        rest(&mut rt);
        assert!(rt.state.home.field.focused, "what is said is typed in the field");
        assert_eq!(rt.state.dictated, usize::from(dictates));
        // Nowhere but on a Mac and on Windows is there anything to say.
        let says = !dictates && cfg!(any(target_os = "macos", target_os = "windows"));
        assert_eq!(rt.state.home.open == Open::Dictation, says, "dictates: {dictates}");
        let said = rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|text| text.contains("and speak")));
        assert_eq!(said, says, "dictates: {dictates}");
    }
}
