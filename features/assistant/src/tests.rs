use ore_ai::{Change, Offer, Provider, Turn};
use ore_core::{Scope, Selection, fixture};
use ore_ui::{Contrast, Theme};
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

use super::*;

pub(crate) struct Host {
    theme: Theme,
    store: MailStore,
    selection: Selection,
    panel: Panel,
    setup: Setup,
    /// The questions asked, each as the request it was given.
    asked: Vec<Asked>,
    stopped: Vec<AskId>,
    /// The messages the reader was sent to.
    shown: Vec<MessageId>,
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

    fn assistant(&self) -> &Setup {
        &self.setup
    }

    fn set_up_assistant(&mut self) {
        self.set_up += 1;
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

/// The toolbar's button over the panel, and what the panel lays over them.
fn view_with_button(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(false, Contrast::Standard);
    let mut layer = Vec::new();
    let panel = view(host, scheme, &mut layer);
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
fn window(selection: Selection, offer: Offer) -> Runtime<Host> {
    let host = Host {
        theme: Theme::ore(),
        store: fixture::demo(),
        selection,
        panel: Panel::default(),
        setup: offering(offer),
        asked: Vec::new(),
        stopped: Vec::new(),
        shown: Vec::new(),
        writing: false,
        written: Vec::new(),
        set_up: 0,
    };
    let mut rt = Runtime::new(host, view_with_button, (WIDTH, 720.0), Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    rt
}

/// The newest message of the work inbox, whose conversation is the demo's longest.
fn design(store: &MailStore) -> MessageId {
    store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0]
}

/// The panel open on the work inbox's newest conversation, the assistant ready.
fn chatting() -> (Runtime<Host>, MessageId) {
    let open = design(&fixture::demo());
    let mut rt = window(Selection::One(open), Offer::Ready);
    click(&mut rt, "assistant-button");
    (rt, open)
}

fn settle(rt: &mut Runtime<Host>) {
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    rt.click(key);
    settle(rt);
}

fn shows(rt: &Runtime<Host>, key: &str) -> bool {
    rt.elements().into_iter().any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

fn texts(rt: &Runtime<Host>) -> Vec<String> {
    rt.elements().into_iter().filter(|element| !element.exiting).filter_map(|element| element.text).collect()
}

fn says(rt: &Runtime<Host>, part: &str) -> bool {
    texts(rt).iter().any(|text| text.contains(part))
}

fn type_text(rt: &mut Runtime<Host>, typed: &str) {
    rt.key(KeyEvent { key: Key::Text(typed.to_owned()), mods: Mods::default() });
    settle(rt);
}

fn press(rt: &mut Runtime<Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

/// What the host does once it has read the mail and the model answered `answer` to the last
/// question asked.
fn answer(rt: &mut Runtime<Host>, answer: &str) {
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
    assert!(!rt.state.panel.is_open());
}

#[test]
fn an_assistant_not_yet_set_up_sends_the_person_to_settings() {
    let mut rt = window(Selection::None, Offer::Unready);
    click(&mut rt, "assistant-button");
    assert_eq!(rt.state.set_up, 1);
    assert!(!rt.state.panel.is_open());
}

#[test]
fn the_button_opens_the_panel_on_the_open_conversation_and_closes_it() {
    let (mut rt, open) = chatting();
    assert!(rt.state.panel.is_open());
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

    click(&mut rt, "assistant-close");
    assert!(!rt.state.panel.is_open());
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
    assert_eq!(asked.question.said, [Turn::person(Starter::Summarize.question(None))]);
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
    assert!(rt.state.panel.is_open(), "Escape stops first");
    assert!(says(&rt, "When is the review?") && !shows(&rt, "assistant-question-0"), "back in the field");
    press(&mut rt, Key::Escape);
    assert!(!rt.state.panel.is_open(), "then closes the panel");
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
    let rows = store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let mut selection = Selection::One(rows[0]);
    let effect = ore_core::selection::step(&mut selection, ore_core::selection::Event::Toggle(rows[1]), &rows);
    assert_eq!(effect, ore_core::selection::Effect::Left, "with a second chosen, neither is open alone");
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
    assert!(rt.state.panel.is_open());
    assert!(says(&rt, "Round two is up."), "the summary is the chat's first answer");
    type_text(&mut rt, "Who decides?");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.asked[0].question.said.len(), 3, "and goes along with what is asked next");
}

#[test]
fn a_new_chat_forgets_what_was_said() {
    let (mut rt, _) = chatting();
    assert!(!shows(&rt, "assistant-new"), "nothing to start over yet");
    click(&mut rt, "assistant-starter-summarize");
    answer(&mut rt, "About the design.");
    click(&mut rt, "assistant-new");
    assert!(!says(&rt, "About the design.") && shows(&rt, "assistant-starters"));
    click(&mut rt, "assistant-starter-summarize");
    assert_eq!(rt.state.asked[1].question.said.len(), 1, "nothing said before goes along");
}
