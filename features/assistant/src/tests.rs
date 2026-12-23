use ore_ai::{Change, Offer, Provider, Turn};
use ore_core::{Scope, Selection, fixture, selection};
use ore_ui::{Contrast, PaneStyle, Theme};
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::adding::Adding;

pub(crate) struct Host {
    theme: Theme,
    pub(crate) store: MailStore,
    pub(crate) selection: Selection,
    pub(crate) panel: Panel,
    /// Whether the panel shows.
    pub(crate) open: bool,
    setup: Setup,
    /// The questions asked, each as the request it was given.
    pub(crate) asked: Vec<Asked>,
    pub(crate) stopped: Vec<AskId>,
    /// The messages the reader was sent to.
    pub(crate) shown: Vec<MessageId>,
    /// Whether a message is being written.
    writing: bool,
    /// The drafts handed to a composer, each with how.
    written: Vec<(Drafted, String)>,
    /// How many times the person was sent to finish setting the assistant up.
    set_up: usize,
}

impl AssistantHost for Host {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn selection(&self) -> &Selection {
        &self.selection
    }

    fn panel(&self) -> &Panel {
        &self.panel
    }

    fn panel_mut(&mut self) -> &mut Panel {
        &mut self.panel
    }

    fn shows_panel(&self) -> bool {
        self.open
    }

    fn show_panel(&mut self) {
        self.open = true;
    }

    fn hide_panel(&mut self) {
        self.open = false;
    }

    fn assistant(&self) -> &Setup {
        &self.setup
    }

    fn reads_in(&self) -> ore_ai::Language {
        self.setup.language.unwrap_or(ore_ai::Language::English)
    }

    fn set_up_assistant(&mut self) {
        self.set_up += 1;
    }

    fn people_matching(&self, typed: &str, limit: usize) -> Vec<Address> {
        let mut people = ore_core::people::People::default();
        self.store.meet_correspondents(&mut people, 1000);
        for sender in self.store.accounts().iter().flat_map(ore_core::Account::senders) {
            people.forget(&sender.email);
        }
        people.matching(typed, limit)
    }

    fn ask(&mut self, asked: Asked) -> AskId {
        self.asked.push(asked);
        AskId(self.asked.len() as u64)
    }

    fn stop(&mut self, ask: AskId) {
        self.stopped.push(ask);
    }

    fn show(&mut self, message: MessageId) {
        self.shown.push(message);
    }

    fn can_insert(&self) -> bool {
        self.writing
    }

    fn write(&mut self, how: Drafted, text: String, _: f64) {
        self.written.push((how, text));
    }
}

/// How wide the panel's pane stands.
const WIDTH: f32 = 360.0;

/// The panel under its bar, as its pane shows it while it does.
fn pane(host: &Host, scheme: &Scheme, layer: &mut Vec<El>) -> Option<El> {
    let bar = host.open.then(|| tools(host, scheme, layer))?;
    Some(rune::col().w(WIDTH).grow(1.0).min_h(0.0).child(bar).child(view(host, scheme, layer)))
}

/// The button beside the mail over the panel, and what the panel lays over them.
fn view_with_button(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(false, Contrast::Standard, PaneStyle::Separate);
    let mut layer = Vec::new();
    let panel = pane(host, scheme, &mut layer);
    let content = rune::col().w_full().h_full().children(button(host, scheme, None)).children(panel);
    rune_kit::root(content, layer)
}

/// An assistant as `offer` says: a server on this computer, its model named once ready.
fn offering(offer: Offer) -> Setup {
    let mut setup = Setup::default();
    if offer != Offer::Off {
        setup.apply(Change::Provider(Some(Provider::Compatible)));
        setup.apply(Change::Endpoint("http://localhost:11434/v1".to_owned()));
    }
    if offer == Offer::Ready {
        setup.apply(Change::Model(Provider::Compatible, "llama".to_owned()));
    }
    setup
}

/// The demo with `selection` chosen and the assistant as `offer` says, the panel closed.
fn host(selection: Selection, offer: Offer) -> Host {
    Host {
        theme: Theme::ore(),
        store: fixture::demo(),
        selection,
        panel: Panel::default(),
        open: false,
        setup: offering(offer),
        asked: Vec::new(),
        stopped: Vec::new(),
        shown: Vec::new(),
        writing: false,
        written: Vec::new(),
        set_up: 0,
    }
}

/// The demo with `selection` chosen and the assistant as `offer` says, the panel closed.
pub(crate) fn window(selection: Selection, offer: Offer) -> Runtime<Host> {
    let env = Env { system_dark: false, scale: 1.0 };
    let mut rt = Runtime::new(host(selection, offer), view_with_button, (WIDTH, 720.0), env);
    rt.frame(0.0);
    rt
}

/// The keys of the mail beside the panel in [`window_beside_mail`]: the newest message of the
/// personal inbox, and every message of that inbox.
pub(crate) const ONE: &str = "mail-one";
pub(crate) const SEVERAL: &str = "mail-several";

/// How wide the mail beside the panel stands in [`window_beside_mail`].
const MAIL_WIDTH: f32 = 160.0;

/// Mail for the pointer to carry, as the app's list has it, and the panel beside it.
fn view_beside_mail(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(false, Contrast::Standard, PaneStyle::Separate);
    let mut layer = Vec::new();
    let inbox = host.store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let mail = |key: &str, messages: &[MessageId]| {
        rune::el().key(key).w_full().h(40.0).drag_payload(ore_core::Carried(messages.to_vec()))
    };
    let list = rune::col().w(MAIL_WIDTH).h_full().child(mail(ONE, &inbox[..1])).child(mail(SEVERAL, &inbox));
    let content = rune::row().w_full().h_full().child(list).children(pane(host, scheme, &mut layer));
    rune_kit::root(content, layer)
}

/// The demo with `selection` chosen and the assistant ready, the panel closed, and beside it
/// mail for the pointer to carry.
pub(crate) fn window_beside_mail(selection: Selection) -> Runtime<Host> {
    let env = Env { system_dark: false, scale: 1.0 };
    let mut rt = Runtime::new(host(selection, Offer::Ready), view_beside_mail, (MAIL_WIDTH + WIDTH, 720.0), env);
    rt.frame(0.0);
    rt
}

/// The newest message of the work inbox, whose conversation is the demo's longest.
pub(crate) fn design(store: &MailStore) -> MessageId {
    store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0]
}

/// The panel open on the work inbox's newest conversation, the assistant ready.
pub(crate) fn chatting() -> (Runtime<Host>, MessageId) {
    let open = design(&fixture::demo());
    let mut rt = window(Selection::One(open), Offer::Ready);
    click(&mut rt, "assistant-button");
    (rt, open)
}

pub(crate) fn settle(rt: &mut Runtime<Host>) {
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);
}

pub(crate) fn click(rt: &mut Runtime<Host>, key: &str) {
    rt.click(key);
    settle(rt);
}

pub(crate) fn shows(rt: &Runtime<Host>, key: &str) -> bool {
    rt.elements().into_iter().any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

pub(crate) fn texts(rt: &Runtime<Host>) -> Vec<String> {
    rt.elements().into_iter().filter(|element| !element.exiting).filter_map(|element| element.text).collect()
}

pub(crate) fn says(rt: &Runtime<Host>, part: &str) -> bool {
    texts(rt).iter().any(|text| text.contains(part))
}

pub(crate) fn type_text(rt: &mut Runtime<Host>, typed: &str) {
    rt.key(KeyEvent { key: Key::Text(typed.to_owned()), mods: Mods::default() });
    settle(rt);
}

pub(crate) fn press(rt: &mut Runtime<Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

/// What the host does once it has read the mail and the model answered `answer` to the last
/// question asked.
pub(crate) fn answer(rt: &mut Runtime<Host>, answer: &str) {
    rt.update(|host, _| {
        let ask = AskId(host.asked.len() as u64);
        assert!(sent(host, ask, 0));
        assert!(answered(host, ask, Ok(answer.to_owned())));
    });
    settle(rt);
}

#[test]
fn no_provider_no_button() {
    let mut rt = window(Selection::None, Offer::Off);
    assert!(!shows(&rt, "assistant-button"));
    rt.update(|host, _| assert!(!toggle(host), "and its key does nothing"));
    assert!(!rt.state.open);
}

#[test]
fn an_assistant_not_yet_set_up_sends_the_person_to_settings() {
    let mut rt = window(Selection::None, Offer::Unready);
    click(&mut rt, "assistant-button");
    assert_eq!(rt.state.set_up, 1);
    assert!(!rt.state.open);
}

#[test]
fn the_button_opens_the_panel_on_the_open_conversation_and_closes_it() {
    let (mut rt, open) = chatting();
    assert!(rt.state.open);
    assert!(shows(&rt, "assistant"));
    let conversation = rt.state.store.conversation(open);
    assert!(conversation.len() > 1, "a conversation of several messages");
    assert!(shows(&rt, "assistant-source-0"), "what the chat is about is plain");
    assert!(says(&rt, &conversation.len().to_string()), "with how many messages it reads");
    for starter in ["summarize", "todo", "reply", "translate"] {
        assert!(shows(&rt, &format!("assistant-starter-{starter}")), "{starter}");
    }
    assert!(says(&rt, "llama"), "the model that answers is named");
    let mut typing = false;
    rt.update(|_, tx| typing = tx.text_focused());
    assert!(typing, "the keyboard is in the field");

    click(&mut rt, "assistant-button");
    assert!(!rt.state.open);
    assert!(!shows(&rt, "assistant"));
}

#[test]
fn a_question_typed_goes_with_the_conversation_and_what_was_said_before() {
    let (mut rt, open) = chatting();
    type_text(&mut rt, "When is the review?");
    press(&mut rt, Key::Enter);
    let [asked] = rt.state.asked.clone().try_into().unwrap();
    let conversation = rt.state.store.conversation(open);
    assert_eq!(asked.reading.messages().collect::<Vec<_>>(), conversation, "the whole conversation is read");
    assert_eq!(asked.question.said, [Turn::person("When is the review?")]);
    assert!(!asked.question.writer.is_empty(), "the model knows who it writes for");
    assert!(!asked.question.today.is_empty());
    assert!(shows(&rt, "assistant-question-0"));
    assert!(shows(&rt, "assistant-working") && says(&rt, "Reading"), "it says the mail is being read");
    assert!(shows(&rt, "assistant-stop"));
    assert!(!rt.state.panel.is_settled());

    answer(&mut rt, "On Friday [1].");
    assert!(shows(&rt, "assistant-answer-0") && says(&rt, "On Friday"));
    assert!(rt.state.panel.is_settled());
    assert!(!shows(&rt, "assistant-starters"), "the starters go once something was asked");

    type_text(&mut rt, "Who joins?");
    click(&mut rt, "assistant-ask");
    let said = &rt.state.asked[1].question.said;
    assert_eq!(
        said,
        &[Turn::person("When is the review?"), Turn::model("On Friday [1]."), Turn::person("Who joins?")],
        "what was said goes along"
    );
}

#[test]
fn a_starter_asks_in_one_press() {
    let (mut rt, _) = chatting();
    click(&mut rt, "assistant-starter-summarize");
    let [asked] = rt.state.asked.clone().try_into().unwrap();
    assert_eq!(asked.question.said, [Turn::person(Starter::Summarize.question(ore_ai::Language::English))]);
}

#[test]
fn an_answer_shows_as_it_is_written_and_can_be_stopped() {
    let (mut rt, _) = chatting();
    click(&mut rt, "assistant-starter-summarize");
    rt.update(|host, _| {
        assert!(sent(host, AskId(1), 0));
        assert!(wrote(host, AskId(1), "They agreed on "));
        assert!(wrote(host, AskId(1), "round two."));
    });
    settle(&mut rt);
    assert!(says(&rt, "They agreed on round two."));
    click(&mut rt, "assistant-stop");
    assert_eq!(rt.state.stopped, [AskId(1)]);
    assert!(shows(&rt, "assistant-answer-0"), "what was written is kept");
    rt.update(|host, _| assert!(!answered(host, AskId(1), Ok("Late.".to_owned())), "a late answer changes nothing"));
    assert!(!says(&rt, "Late."));
}

#[test]
fn stopping_before_anything_is_written_puts_the_question_back() {
    let (mut rt, _) = chatting();
    type_text(&mut rt, "When is the review?");
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.stopped, [AskId(1)]);
    assert!(rt.state.open, "Escape stops first");
    assert!(says(&rt, "When is the review?") && !shows(&rt, "assistant-question-0"), "back in the field");
    press(&mut rt, Key::Escape);
    assert!(!rt.state.open, "then closes the panel");
}

#[test]
fn a_failure_says_why_and_asks_again() {
    let (mut rt, _) = chatting();
    click(&mut rt, "assistant-starter-summarize");
    rt.update(|host, _| assert!(answered(host, AskId(1), Err(Failure::NoKey))));
    settle(&mut rt);
    assert!(shows(&rt, "assistant-failed") && says(&rt, &Failure::NoKey.to_string()));
    click(&mut rt, "assistant-failed-settings");
    assert_eq!(rt.state.set_up, 1);
    click(&mut rt, "assistant-again");
    assert_eq!(rt.state.asked.len(), 2, "the same question goes again");
    assert_eq!(rt.state.asked[0].question.said, rt.state.asked[1].question.said);
}

#[test]
fn a_cited_message_is_a_press_from_the_reader() {
    let (mut rt, open) = chatting();
    click(&mut rt, "assistant-starter-summarize");
    answer(&mut rt, "Round two is up [1].");
    let first = rt.state.store.conversation(open)[0];
    let link = rt
        .elements()
        .into_iter()
        .find(|element| element.role == "link" && element.label.as_deref() == Some("Message 1"))
        .expect("the number is a link");
    let [x, y, w, h] = link.rect;
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    settle(&mut rt);
    assert_eq!(rt.state.shown, [first], "the oldest message of the conversation is its first");
}

#[test]
fn a_draft_is_a_card_that_goes_to_a_composer() {
    let (mut rt, open) = chatting();
    click(&mut rt, "assistant-starter-reply");
    answer(&mut rt, "Here is a reply.\n<email>\nHi Nok,\n\nFriday works.\n</email>");
    assert!(shows(&rt, "assistant-draft-0-1"), "the email shows as a draft");
    assert!(says(&rt, "Friday works."));
    // No message is being written: the draft replies to the open message.
    click(&mut rt, "assistant-draft-0-1-use");
    assert_eq!(rt.state.written, [(Drafted::Reply(open), "Hi Nok,\n\nFriday works.".to_owned())]);

    click(&mut rt, "assistant-draft-0-1-more");
    click(&mut rt, "assistant-draft-0-1-new");
    assert_eq!(rt.state.written[1].0, Drafted::New);

    // While one is, the draft goes into it first.
    rt.state.writing = true;
    rt.invalidate();
    settle(&mut rt);
    click(&mut rt, "assistant-draft-0-1-use");
    assert_eq!(rt.state.written[2].0, Drafted::Insert);
}

#[test]
fn each_conversation_has_its_own_chat_and_gets_it_back() {
    let (mut rt, open) = chatting();
    click(&mut rt, "assistant-starter-summarize");
    answer(&mut rt, "About the design.");
    let other = rt.state.store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX))[0];
    assert!(!rt.state.store.conversation(open).contains(&other));

    rt.update(|host, _| {
        host.selection = Selection::One(other);
        assert!(follow(host));
        assert!(!follow(host), "once");
    });
    settle(&mut rt);
    assert!(!says(&rt, "About the design."), "another conversation, another chat");
    assert!(shows(&rt, "assistant-starters"));

    // Another message of the first conversation is the same chat.
    let sibling = rt.state.store.conversation(open)[0];
    rt.update(|host, _| {
        host.selection = Selection::One(sibling);
        assert!(follow(host));
    });
    settle(&mut rt);
    assert!(says(&rt, "About the design."), "the chat is as it was left");
    assert_eq!(rt.state.panel.chats.len(), 1, "the chat nothing was asked in is let go");
}

#[test]
fn several_chosen_messages_are_what_the_chat_reads() {
    let store = fixture::demo();
    let rows = selection::Rows::from(store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX)).into_owned());
    let mut selection = Selection::One(rows[0]);
    let effect = selection::step(&mut selection, selection::Event::Toggle(rows[1]), &rows);
    assert_eq!(effect, selection::Effect::Left, "with a second chosen, neither is open alone");
    let mut rt = window(selection, Offer::Ready);
    click(&mut rt, "assistant-button");
    assert!(says(&rt, "2 selected messages"));
    assert!(shows(&rt, "assistant-starter-summarize") && !shows(&rt, "assistant-starter-reply"));
    click(&mut rt, "assistant-starter-summarize");
    let mut read: Vec<MessageId> = rt.state.asked[0].reading.messages().collect();
    read.sort();
    let mut chosen = vec![rows[0], rows[1]];
    chosen.sort();
    assert_eq!(read, chosen);
}

#[test]
fn with_nothing_chosen_the_chat_is_about_no_mail() {
    let mut rt = window(Selection::None, Offer::Ready);
    click(&mut rt, "assistant-button");
    assert!(shows(&rt, "assistant-no-mail") && !shows(&rt, "assistant-starters"));
    type_text(&mut rt, "Write a short thank-you note.");
    press(&mut rt, Key::Enter);
    assert!(rt.state.asked[0].reading.is_empty());
    assert!(says(&rt, "Thinking…"));
}

#[test]
fn a_summary_is_gone_on_with_in_the_chat() {
    let open = design(&fixture::demo());
    let mut rt = window(Selection::One(open), Offer::Ready);
    rt.update(|host, _| follow_up(host, "Summarize this for me.", "- Round two is up."));
    settle(&mut rt);
    assert!(rt.state.open);
    assert!(says(&rt, "Round two is up."), "the summary is the chat's first answer");
    type_text(&mut rt, "Who decides?");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.asked[0].question.said.len(), 3, "and goes along with what is asked next");
}

#[test]
fn a_new_chat_begins_with_nothing_said_before() {
    let (mut rt, _) = chatting();
    assert!(!shows(&rt, "assistant-new"), "nothing to begin again yet");
    click(&mut rt, "assistant-starter-summarize");
    answer(&mut rt, "About the design.");
    click(&mut rt, "assistant-new");
    assert!(!says(&rt, "About the design.") && shows(&rt, "assistant-starters"));
    click(&mut rt, "assistant-starter-summarize");
    assert_eq!(rt.state.asked[1].question.said.len(), 1, "nothing said before goes along");
}

/// The titles of the mail the chat that shows reads, a chip to each.
pub(crate) fn chips(rt: &Runtime<Host>) -> Vec<String> {
    let chat = rt.state.panel.shown_chat().expect("a chat shows");
    chat.reading(&rt.state.store).groups.iter().map(|group| group.title.clone()).collect()
}

/// Whether a mention's list is over the field.
fn offers(rt: &Runtime<Host>) -> bool {
    shows(rt, &format!("{}-content", adding::LIST))
}

/// What the field of the chat that shows reads.
fn typed(rt: &Runtime<Host>) -> String {
    rt.state.panel.shown_chat().expect("a chat shows").field.text.clone()
}

#[test]
fn the_mail_with_the_people_of_a_conversation_is_added_with_one_press_and_taken_out_again() {
    let (mut rt, _) = chatting();
    assert_eq!(chips(&rt).len(), 1);
    assert!(shows(&rt, "assistant-suggest-0"), "someone of the conversation has other mail");
    assert!(!shows(&rt, "assistant-source-0-remove"), "what the chat is about stays");

    click(&mut rt, "assistant-suggest-0");
    let read = chips(&rt);
    assert_eq!(read.len(), 2);
    assert!(read[1].starts_with("Mail with "), "{read:?}");
    assert!(says(&rt, &read[1]), "a chip says so");
    let suggested = rt.state.panel.shown_chat().unwrap().suggested(&rt.state.store);
    assert!(!suggested.iter().any(|source| source.title(&rt.state.store) == read[1]), "suggested no more");

    // A question takes it along, its messages numbered after the conversation's.
    click(&mut rt, "assistant-starter-summarize");
    let asked = rt.state.asked.last().unwrap().clone();
    assert_eq!(asked.reading.groups.len(), 2);
    let conversation = asked.reading.groups[0].messages.len();
    assert!(asked.reading.groups[1].messages.iter().all(|&(number, _)| number as usize > conversation));
    assert!(asked.reading.groups[1].given <= asked.reading.groups[1].of);
    answer(&mut rt, "Done.");

    click(&mut rt, "assistant-source-1-remove");
    assert_eq!(chips(&rt).len(), 1);
    assert!(shows(&rt, "assistant-suggest-0"), "and it is suggested again");
}

#[test]
fn a_mention_looks_through_the_mail_and_return_adds_what_is_highlighted() {
    let (mut rt, _) = chatting();
    type_text(&mut rt, "@");
    assert!(offers(&rt), "the people of the conversation, before anything is typed");
    type_text(&mut rt, "build");
    let Adding::Offering { picks, .. } = &rt.state.panel.shown_chat().unwrap().adding else {
        panic!("the nightly builds are found");
    };
    let kinds: Vec<&str> = picks
        .iter()
        .map(|pick| match pick.source {
            Source::Person(_) => "person",
            Source::Conversation(_) => "conversation",
            Source::Search(_) => "search",
            Source::Messages { .. } => "messages",
            Source::File { .. } => "file",
        })
        .collect();
    assert_eq!(kinds, ["person", "conversation", "conversation", "search"], "who, which, then all of it");
    let first = picks[0].source.title(&rt.state.store);

    press(&mut rt, Key::Enter);
    assert!(rt.state.asked.is_empty(), "Return added the mail; nothing was asked");
    assert_eq!(chips(&rt), [chips(&rt)[0].clone(), first]);
    assert_eq!(typed(&rt), "", "the mention is a chip now");
    assert!(!offers(&rt));

    // Typed within a question, the rest of it stays. One conversation found is offered as itself:
    // all the words find would say no more.
    type_text(&mut rt, "compare with @rust");
    let Adding::Offering { picks, .. } = &rt.state.panel.shown_chat().unwrap().adding else {
        panic!("the newsletter is found");
    };
    assert!(matches!(picks.last().unwrap().source, Source::Conversation(_)), "{picks:?}");
    let last = picks.len() - 1;
    press(&mut rt, Key::Up);
    assert!(shows(&rt, &format!("{}-option-{last}", adding::LIST)));
    press(&mut rt, Key::Enter);
    assert_eq!(typed(&rt), "compare with ");
    assert_eq!(chips(&rt).len(), 3);
    assert_eq!(chips(&rt)[2], "This week in Rust: faster incremental builds", "Up went round to the last");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.asked.len(), 1, "with no mention open, Return asks");
    assert_eq!(rt.state.asked[0].reading.groups.len(), 3);
}

#[test]
fn escape_sends_a_mentions_list_away_and_leaves_the_words() {
    let (mut rt, _) = chatting();
    type_text(&mut rt, "ask @rust");
    assert!(offers(&rt));
    press(&mut rt, Key::Escape);
    assert!(!offers(&rt));
    assert!(rt.state.open, "Escape closed the list, not the panel");
    assert_eq!(typed(&rt), "ask @rust");
    type_text(&mut rt, "y");
    assert!(!offers(&rt), "it stays away for this mention");
    assert_eq!(chips(&rt).len(), 1);

    // A mention that finds nothing offers nothing.
    rt.update(|host, _| host.panel.shown_chat_mut().unwrap().field.replace_text(String::new()));
    type_text(&mut rt, "@zzzzqqqq");
    assert!(!offers(&rt));
    assert_eq!(rt.state.panel.shown_chat().unwrap().adding, Adding::Idle);
}

#[test]
fn the_add_button_begins_a_mention_and_someones_mail_is_found_by_name() {
    let mut rt = window(Selection::None, Offer::Ready);
    click(&mut rt, "assistant-button");
    assert!(shows(&rt, "assistant-no-mail"));
    click(&mut rt, "assistant-add");
    assert_eq!(typed(&rt), "@");
    assert!(offers(&rt), "it says what to type");
    assert!(says(&rt, "Type a name, a subject or a few words"));

    type_text(&mut rt, "ploy");
    let Adding::Offering { picks, .. } = &rt.state.panel.shown_chat().unwrap().adding else {
        panic!("Ploy is found");
    };
    let Source::Person(person) = &picks[0].source else { panic!("people come first: {picks:?}") };
    assert!(person.display_name().contains("Ploy"));
    click(&mut rt, &format!("{}-option-0", adding::LIST));
    assert_eq!(chips(&rt), ["Mail with Ploy Srisuk"]);
    assert!(!shows(&rt, "assistant-no-mail"));
    assert!(shows(&rt, "assistant-source-0-remove"));

    // The same mail is never read twice.
    type_text(&mut rt, "@ploy");
    let chat = rt.state.panel.shown_chat().unwrap();
    if let Adding::Offering { picks, .. } = &chat.adding {
        assert!(!picks.iter().any(|pick| matches!(pick.source, Source::Person(_))), "{picks:?}");
    }
}

#[test]
fn a_message_cited_from_other_mail_shows_beside_the_chat_that_cited_it() {
    let (mut rt, open) = chatting();
    click(&mut rt, "assistant-suggest-0");
    click(&mut rt, "assistant-starter-summarize");
    let asked = rt.state.asked.last().unwrap().clone();
    let &(number, other) = asked.reading.groups[1].messages.last().expect("the person has other mail");
    answer(&mut rt, &format!("They wrote before [{number}]."));
    let shown = rt.state.panel.shown;

    let link = rt.elements().into_iter().find(|element| element.role == "link").expect("the citation is a link");
    let [x, y, w, h] = link.rect;
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    settle(&mut rt);
    assert_eq!(rt.state.shown, [other]);

    // The app opens it in the reader; the chat that cited it stays.
    rt.update(|host, _| {
        host.selection = Selection::One(other);
        assert!(!follow(host));
    });
    assert_eq!(rt.state.panel.shown, shown);
    assert!(says(&rt, "They wrote before"));

    // Other mail chosen in the list has the panel follow again, and back.
    let store = fixture::demo();
    let third = store
        .messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX))
        .iter()
        .copied()
        .find(|id| *id != other && !store.conversation(open).contains(id) && !store.conversation(other).contains(id))
        .unwrap();
    rt.update(|host, _| {
        host.selection = Selection::One(third);
        assert!(follow(host));
    });
    assert_ne!(rt.state.panel.shown, shown);
    rt.update(|host, _| {
        host.selection = Selection::One(open);
        assert!(follow(host));
    });
    assert_eq!(rt.state.panel.shown, shown, "the chat about the conversation, as it was left");
    assert_eq!(chips(&rt).len(), 2);
}

#[test]
fn messages_added_from_their_menu_open_the_panel_and_are_read_with_what_is_chosen() {
    let store = fixture::demo();
    let open = design(&store);
    let others: Vec<MessageId> = store
        .messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX))
        .iter()
        .copied()
        .filter(|id| !store.conversation(open).contains(id))
        .take(3)
        .collect();
    let mut rt = window(Selection::One(open), Offer::Ready);
    rt.update(|host, _| add(host, &others[..1]));
    settle(&mut rt);
    assert!(rt.state.open);
    assert_eq!(chips(&rt).len(), 2, "its conversation, beside the one open");

    rt.update(|host, _| {
        add(host, &others[..1]);
        add(host, &[open]);
        add(host, &[]);
    });
    assert_eq!(chips(&rt).len(), 2, "mail the chat reads already is added once");

    rt.update(|host, _| add(host, &others[1..]));
    settle(&mut rt);
    assert_eq!(chips(&rt)[2], "2 messages");

    // Starting the chat over keeps the mail the person added.
    click(&mut rt, "assistant-starter-summarize");
    answer(&mut rt, "Done.");
    click(&mut rt, "assistant-new");
    assert!(shows(&rt, "assistant-starters"));
    assert_eq!(chips(&rt).len(), 3);
}
