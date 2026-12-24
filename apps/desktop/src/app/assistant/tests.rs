use std::sync::Mutex;
use std::time::Duration;

use ore_ai::Offer;
use ore_core::Scope;
use ore_keychain::MemoryKeychain;

use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::testing::{click, reading, settle, shows, texts, window};

/// A provider answering every request as `answer` does, keeping each it was sent.
struct Scripted {
    answer: fn(&Request) -> Result<Response, FetchError>,
    sent: Mutex<Vec<Request>>,
}

impl Scripted {
    fn answering(answer: fn(&Request) -> Result<Response, FetchError>) -> Arc<Self> {
        Arc::new(Self { answer, sent: Mutex::new(Vec::new()) })
    }

    fn sent(&self) -> Vec<Request> {
        self.sent.lock().unwrap().clone()
    }
}

impl Http for Scripted {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        self.sent.lock().unwrap().push(request.clone());
        (self.answer)(request)
    }
}

fn ok(json: &str) -> Result<Response, FetchError> {
    Ok(Response {
        status: 200,
        content_type: Some("application/json".to_owned()),
        retry_after: None,
        body: json.as_bytes().to_vec(),
    })
}

/// A Chat Completions answer saying `text`, or the models listed, as the request asks.
fn openai(request: &Request) -> Result<Response, FetchError> {
    if request.url.ends_with("/models") {
        return ok(
            r#"{"data":[{"id":"gpt-old","created":1},{"id":"gpt-new","created":2},{"id":"whisper-1","created":3}]}"#,
        );
    }
    ok(r#"{"choices":[{"message":{"content":"- They met on Friday.\n- Nok sends the deck."}}]}"#)
}

/// OpenAI chosen, its model `gpt-new`, a key kept when `keyed`.
fn openai_setup(keyed: bool) -> Setup {
    let mut setup = Setup::default();
    setup.apply(Change::Provider(Some(Provider::OpenAi)));
    setup.apply(Change::Model(Provider::OpenAi, "gpt-new".to_owned()));
    setup.apply(Change::Key(Provider::OpenAi, keyed));
    setup
}

/// A credential store that keeps a key only once it is unlocked: until the guard on `locked` goes,
/// keeping waits, as it does for a person asked to unlock their keychain.
struct Unlocking {
    keys: MemoryKeychain,
    locked: Mutex<()>,
}

impl Vault for Unlocking {
    fn secret(&self, name: &str) -> Result<Option<Secret>, ore_keychain::Error> {
        self.keys.secret(name)
    }

    fn keep(&self, name: &str, secret: &Secret) -> Result<(), ore_keychain::Error> {
        let _unlocked = self.locked.lock().unwrap();
        self.keys.keep(name, secret)
    }

    fn forget(&self, name: &str) -> Result<(), ore_keychain::Error> {
        self.keys.forget(name)
    }
}

fn vault_with(provider: Provider, key: &str) -> Arc<MemoryKeychain> {
    let vault = Arc::new(MemoryKeychain::new());
    vault.keep(provider.name(), &Secret::new(key)).unwrap();
    vault
}

/// What the assistant's workers do, waiting for `count` things.
fn wait_for(assistant: &mut Assistant, count: usize) -> Vec<Done> {
    let deadline = rune::time::now() + Duration::from_secs(10);
    let mut done = Vec::new();
    while done.len() < count {
        assert!(rune::time::now() < deadline, "the workers finish");
        done.extend(assistant.done());
        std::thread::yield_now();
    }
    assert!(assistant.is_idle());
    done
}

/// The one answer the workers give, waiting for it.
fn answered(assistant: &mut Assistant) -> (AskId, Purpose, Provider, Result<String, Failure>) {
    match wait_for(assistant, 1).pop() {
        Some(Done::Answered { ask, purpose, provider, answer }) => (ask, purpose, provider, answer),
        other => panic!("an answer, not {other:?}"),
    }
}

/// The one thing the workers do, waiting for it.
fn one(assistant: &mut Assistant) -> Done {
    let mut done = wait_for(assistant, 1);
    assert_eq!(done.len(), 1);
    done.remove(0)
}

fn task() -> Task {
    Task::Summarize { mail: "Nok: Friday works.".to_owned(), answer_in: None }
}

#[test]
fn a_request_goes_with_the_key_kept_and_its_answer_comes_back_by_its_id() {
    let provider = Scripted::answering(openai);
    let vault = vault_with(Provider::OpenAi, "sk-test");
    let mut assistant = Assistant::new(openai_setup(true), provider.clone(), vault, Wake::default());
    let ask = assistant.ask(Purpose::Summary, task());
    assert!(!assistant.is_idle());
    let (came, purpose, from, answer) = answered(&mut assistant);
    assert_eq!((came, purpose, from), (ask, Purpose::Summary, Provider::OpenAi));
    assert_eq!(answer.unwrap(), "- They met on Friday.\n- Nok sends the deck.");
    let [sent] = provider.sent().try_into().unwrap();
    assert_eq!(sent.url, "https://api.openai.com/v1/chat/completions");
    assert!(sent.headers.contains(&("Authorization", "Bearer sk-test".to_owned())));
}

#[test]
fn a_provider_needing_a_key_and_finding_none_says_so_without_asking() {
    let provider = Scripted::answering(openai);
    let mut assistant =
        Assistant::new(openai_setup(true), provider.clone(), Arc::new(MemoryKeychain::new()), Wake::default());
    assistant.ask(Purpose::Writing, task());
    let (.., answer) = answered(&mut assistant);
    assert_eq!(answer, Err(Failure::NoKey));
    assert!(provider.sent().is_empty());
}

#[test]
fn a_server_on_this_computer_is_asked_without_a_key() {
    let provider = Scripted::answering(openai);
    let mut setup = Setup::default();
    setup.apply(Change::Provider(Some(Provider::Compatible)));
    setup.apply(Change::Endpoint("http://localhost:11434/v1".to_owned()));
    setup.apply(Change::Model(Provider::Compatible, "llama".to_owned()));
    let mut assistant = Assistant::new(setup, provider.clone(), Arc::new(MemoryKeychain::new()), Wake::default());
    assistant.ask(Purpose::Writing, task());
    let (.., answer) = answered(&mut assistant);
    assert!(answer.is_ok());
    let [sent] = provider.sent().try_into().unwrap();
    assert_eq!(sent.url, "http://localhost:11434/v1/chat/completions");
    assert!(sent.headers.iter().all(|(name, _)| *name != "Authorization"));
}

#[test]
fn an_assistant_not_set_up_answers_that_at_once() {
    let provider = Scripted::answering(openai);
    let mut assistant =
        Assistant::new(Setup::default(), provider.clone(), Arc::new(MemoryKeychain::new()), Wake::default());
    let ask = assistant.ask(Purpose::Summary, task());
    assert_eq!(
        assistant.done(),
        [Done::Answered { ask, purpose: Purpose::Summary, provider: Provider::OpenAi, answer: Err(Failure::NotSetUp) }]
    );
    assert!(provider.sent().is_empty());
}

#[test]
fn a_provider_out_of_reach_says_why() {
    let provider = Scripted::answering(|_| Err(FetchError::Unreachable("no route to host".to_owned())));
    let vault = vault_with(Provider::OpenAi, "sk-test");
    let mut assistant = Assistant::new(openai_setup(true), provider, vault, Wake::default());
    assistant.ask(Purpose::Writing, task());
    let (.., answer) = answered(&mut assistant);
    assert_eq!(answer, Err(Failure::Unreachable("no route to host".to_owned())));
}

#[test]
fn keys_are_kept_and_forgotten_by_provider_and_the_models_listed_with_them() {
    let provider = Scripted::answering(openai);
    let vault = Arc::new(MemoryKeychain::new());
    let mut assistant = Assistant::new(openai_setup(false), provider.clone(), vault.clone(), Wake::default());
    let kept = assistant.keep(Provider::OpenAi, Secret::new("sk-new"));
    let done = one(&mut assistant);
    assert_eq!(done, Done::Keyed { ask: kept, provider: Provider::OpenAi, kept: true, done: Ok(()) });
    assert_eq!(vault.secret("openai").unwrap().map(|key| key.expose().to_owned()).as_deref(), Some("sk-new"));

    let endpoint = Endpoint::parse(Provider::OpenAi.base().unwrap()).unwrap();
    let listed = assistant.list(Provider::OpenAi, endpoint);
    let done = one(&mut assistant);
    assert_eq!(done, Done::Listed { ask: listed, listed: Ok(vec!["gpt-new".to_owned(), "gpt-old".to_owned()]) });

    let forgot = assistant.forget(Provider::OpenAi);
    let done = one(&mut assistant);
    assert_eq!(done, Done::Keyed { ask: forgot, provider: Provider::OpenAi, kept: false, done: Ok(()) });
    assert!(vault.secret("openai").unwrap().is_none());
}

/// The demo reading its newest inbox message, the assistant reaching `provider` with a key for
/// OpenAI.
fn reading_with(provider: Arc<Scripted>) -> (rune::Runtime<App>, std::sync::mpsc::Receiver<()>) {
    let (mut app, _) = reading(Scope::AllInboxes);
    let vault = vault_with(Provider::OpenAi, "sk-test");
    app.assistant = Assistant::new(openai_setup(true), provider, vault, app.wake.clone());
    window(app)
}

#[test]
fn summarize_sums_up_the_open_conversation_in_the_reader() {
    let provider = Scripted::answering(openai);
    let (mut rt, woken) = reading_with(provider.clone());
    assert_eq!(rt.state.assistant.setup().offer(), Offer::Ready);
    click(&mut rt, &woken, "reader-summarize");
    assert!(shows(&rt, "They met on Friday."), "the summary shows");
    assert!(shows(&rt, "Nok sends the deck."));
    let [sent] = provider.sent().try_into().unwrap();
    assert!(String::from_utf8_lossy(&sent.body).contains("<conversation>"), "the conversation went, fenced");
}

#[test]
fn a_key_the_store_no_longer_has_is_asked_for_again() {
    let provider = Scripted::answering(openai);
    let (mut app, _) = reading(Scope::AllInboxes);
    app.assistant = Assistant::new(openai_setup(true), provider, Arc::new(MemoryKeychain::new()), app.wake.clone());
    let (mut rt, woken) = window(app);
    click(&mut rt, &woken, "reader-summarize");
    assert!(shows(&rt, &Failure::NoKey.to_string()));
    assert!(!rt.state.assistant.setup().has_key(Provider::OpenAi), "Settings asks for a key again");
    click(&mut rt, &woken, "reader-summary-settings");
    assert_eq!(rt.state.settings.page(), Some(Page::Ai));
}

#[test]
fn a_key_saved_in_settings_lists_the_models_and_the_one_chosen_readies_the_assistant() {
    let provider = Scripted::answering(openai);
    let (mut app, _) = reading(Scope::AllInboxes);
    let vault = Arc::new(Unlocking { keys: MemoryKeychain::new(), locked: Mutex::new(()) });
    app.assistant = Assistant::new(Setup::default(), provider.clone(), vault.clone(), app.wake.clone());
    let (mut rt, woken) = window(app);
    rt.update(|app, _| {
        assert!(app.change_ai(Change::Provider(Some(Provider::OpenAi))));
        app.set_up_assistant();
    });
    settle(&mut rt, &woken);
    assert_eq!(rt.state.assistant.setup().offer(), Offer::Unready);

    click(&mut rt, &woken, "settings-ai-key");
    rt.key(KeyEvent { key: Key::Text("sk-test".to_owned()), mods: Mods::default() });
    // The store keeps the key a while after the press, as a busy one does: the models are listed
    // in the same look that takes the key in, with nothing left for a later one.
    let locked = vault.locked.lock().unwrap();
    rt.click("settings-ai-key-save");
    drop(locked);
    settle(&mut rt, &woken);
    assert!(rt.state.assistant.setup().has_key(Provider::OpenAi));
    assert!(vault.keys.secret("openai").unwrap().is_some(), "kept in the store, not the preferences");
    assert!(rt.find("settings-ai-model-trigger").is_some(), "the models listed with the key");
    assert!(provider.sent().iter().any(|sent| sent.url.ends_with("/models")));

    rt.update(|app, _| assert!(app.change_ai(Change::Model(Provider::OpenAi, "gpt-new".to_owned()))));
    assert_eq!(rt.state.assistant.setup().offer(), Offer::Ready);
}

#[test]
fn a_reply_is_written_with_the_assistant() {
    let provider = Scripted::answering(openai);
    let (mut rt, woken) = reading_with(provider.clone());
    rt.update(|app, _| {
        let open = app.selection.open().unwrap();
        assert!(composer::open(app, composer::Request::Answer(open, ore_core::Answer::Reply)));
    });
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "composer-1-assist");
    click(&mut rt, &woken, "composer-1-assist-write");
    let [sent] = provider.sent().try_into().unwrap();
    assert!(String::from_utf8_lossy(&sent.body).contains("<conversation>"), "written from what it quotes");
    assert!(shows(&rt, "They met on Friday."), "the reply holds what the assistant wrote");
}

/// A Chat Completions answer with an email in it.
fn drafting(_: &Request) -> Result<Response, FetchError> {
    ok(r#"{"choices":[{"message":{"content":"Sure.\n<email>\nHi Nok,\n\nFriday works for me.\n</email>"}}]}"#)
}

/// A Chat Completions answer citing the first message it read.
fn citing(_: &Request) -> Result<Response, FetchError> {
    ok(r#"{"choices":[{"message":{"content":"Round two is up [1]."}}]}"#)
}

/// Whether an element keyed `key` is on screen.
fn on_screen(rt: &rune::Runtime<App>, key: &str) -> bool {
    rt.elements().into_iter().any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

#[test]
fn the_chat_answers_from_the_whole_conversation_read_off_the_disk() {
    let provider = Scripted::answering(openai);
    let (mut app, _) = reading(Scope::Mailbox(ore_core::fixture::WORK_INBOX));
    let open = app.selection.open().unwrap();
    let conversation = app.store.conversation(open);
    assert!(conversation.len() > 1, "a conversation of several messages");
    app.assistant = Assistant::new(openai_setup(true), provider.clone(), vault_with(Provider::OpenAi, "sk-test"), {
        app.wake.clone()
    });
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "assistant-button");
    assert!(on_screen(&rt, "assistant"), "the panel opens beside the mail");
    click(&mut rt, &woken, "assistant-starter-summarize");
    assert!(shows(&rt, "They met on Friday."), "the answer shows in the chat");
    assert!(rt.state.assistant.is_idle() && rt.state.assistant_panel.is_settled());

    let [sent] = provider.sent().try_into().unwrap();
    let body = String::from_utf8_lossy(&sent.body).into_owned();
    assert!(body.contains("<mail>"), "the mail went, fenced");
    for number in 1..=conversation.len() {
        assert!(body.contains(&format!("[{number}] From:")), "message {number} of the conversation went");
    }
    assert!(body.contains("Summarize this for me."));
    // Bodies read for the chat alone are let go once it has their words.
    let kept = conversation.iter().filter(|&&message| rt.state.bodies.keeps(message)).count();
    assert!(kept < conversation.len() || conversation.len() <= 8, "none is kept for the chat's sake");
}

#[test]
fn a_draft_from_the_chat_opens_a_reply_saying_it_and_goes_into_the_message_being_written() {
    let (mut rt, woken) = reading_with(Scripted::answering(drafting));
    let open = rt.state.selection.open().unwrap();
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "assistant-button");
    click(&mut rt, &woken, "assistant-starter-reply");
    assert!(on_screen(&rt, "assistant-draft-0-1"), "the email is a draft card");
    assert!(!rt.state.dock.takes_text());

    click(&mut rt, &woken, "assistant-draft-0-1-use");
    assert!(rt.state.dock.takes_text(), "a reply opens, written in");
    let body = rt
        .elements()
        .into_iter()
        .filter(|element| element.role == "textbox")
        .filter_map(|element| element.text)
        .find(|text| text.starts_with("Hi Nok,"))
        .expect("the reply's text");
    click(&mut rt, &woken, "composer-1-quoted");
    assert!(texts(&rt).iter().any(|text| text.contains("wrote:")), "the reply quotes the message it answers");
    assert!(body.starts_with("Hi Nok,\n\nFriday works for me."), "the reply starts out saying the draft: {body}");
    assert!(rt.state.store.message(open).is_some());

    // With a message being written, the draft goes into it instead.
    assert!(on_screen(&rt, "assistant-draft-0-1-use"));
    assert!(shows(&rt, "Insert"));
}

#[test]
fn a_summary_goes_on_in_the_chat_beside_the_mail() {
    let provider = Scripted::answering(openai);
    let (mut rt, woken) = reading_with(provider.clone());
    click(&mut rt, &woken, "reader-summarize");
    click(&mut rt, &woken, "reader-summary-follow-up");
    assert!(on_screen(&rt, "assistant") && !on_screen(&rt, "reader-summary"), "the summary moves to the chat");
    assert!(shows(&rt, "They met on Friday."), "as its first answer");

    crate::testing::type_text(&mut rt, "Who sends the deck?");
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt, &woken);
    let sent = provider.sent();
    let asked = String::from_utf8_lossy(&sent.last().unwrap().body).into_owned();
    assert_eq!(sent.len(), 2, "the summary, then the question");
    assert!(asked.contains("They met on Friday.") && asked.contains("Who sends the deck?"), "{asked}");
    assert!(asked.contains("<mail>"), "and the conversation, read for the chat");
}

/// A provider whose answer comes as events, each piece once the test lets it through.
struct Streaming {
    pieces: Vec<&'static str>,
    go: Mutex<std::sync::mpsc::Receiver<()>>,
    left_off: std::sync::atomic::AtomicBool,
}

impl Http for Streaming {
    fn send(&self, _: &Request) -> Result<Response, FetchError> {
        Err(FetchError::Unreachable("this provider is listened to".to_owned()))
    }

    fn listen(&self, _: &Request, hear: &mut dyn FnMut(&[u8]) -> bool) -> Result<u16, FetchError> {
        for piece in &self.pieces {
            if self.go.lock().unwrap().recv().is_err() {
                break;
            }
            let event = format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{piece}\"}}}}]}}\n\n");
            if !hear(event.as_bytes()) {
                self.left_off.store(true, std::sync::atomic::Ordering::Relaxed);
                break;
            }
        }
        Ok(200)
    }
}

/// Runs frames, each once the window is woken, until `met`.
fn until(
    rt: &mut rune::Runtime<App>,
    woken: &std::sync::mpsc::Receiver<()>,
    met: impl Fn(&rune::Runtime<App>) -> bool,
) {
    loop {
        rt.frame(1.0 / 60.0);
        if met(rt) {
            return;
        }
        woken.recv_timeout(Duration::from_secs(10)).expect("finished work wakes the window");
    }
}

#[test]
fn an_answer_shows_as_the_model_writes_it_and_stop_leaves_it_off() {
    let (go, pieces) = std::sync::mpsc::channel();
    let provider = Arc::new(Streaming {
        pieces: vec!["They agreed on ", "round two.", " Nok sends the deck."],
        go: Mutex::new(pieces),
        left_off: std::sync::atomic::AtomicBool::new(false),
    });
    let (mut app, _) = reading(Scope::AllInboxes);
    app.assistant =
        Assistant::new(openai_setup(true), provider.clone(), vault_with(Provider::OpenAi, "sk-test"), app.wake.clone());
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "assistant-button");
    rt.click("assistant-starter-summarize");

    go.send(()).unwrap();
    until(&mut rt, &woken, |rt| shows(rt, "They agreed on"));
    assert!(on_screen(&rt, "assistant-stop"), "still being written");
    go.send(()).unwrap();
    until(&mut rt, &woken, |rt| shows(rt, "They agreed on round two."));

    rt.click("assistant-stop");
    rt.frame(1.0 / 60.0);
    go.send(()).unwrap();
    settle(&mut rt, &woken);
    assert!(provider.left_off.load(std::sync::atomic::Ordering::Relaxed), "the worker let the answer go");
    assert!(shows(&rt, "They agreed on round two."), "what was written is kept");
    assert!(!shows(&rt, "Nok sends the deck."), "and nothing after the stop");
    assert!(on_screen(&rt, "assistant-answer-0") && !on_screen(&rt, "assistant-stop"));
}

#[test]
fn a_cited_message_opens_in_the_reader_beside_the_same_chat() {
    let provider = Scripted::answering(citing);
    let (mut app, _) = reading(Scope::Mailbox(ore_core::fixture::WORK_INBOX));
    let open = app.selection.open().unwrap();
    let first = app.store.conversation(open)[0];
    assert_ne!(first, open);
    app.assistant =
        Assistant::new(openai_setup(true), provider, vault_with(Provider::OpenAi, "sk-test"), app.wake.clone());
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "assistant-button");
    click(&mut rt, &woken, "assistant-starter-summarize");
    let scope = rt.state.scope;
    rt.update(|app, _| ore_feature_assistant::AssistantHost::show(app, first));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.selection.open(), Some(first), "the cited message is the one open");
    assert_eq!(rt.state.scope, scope, "the list stays where it was");
    assert!(shows(&rt, "Round two is up"), "the chat about its conversation still shows");
}

#[test]
fn mail_added_from_its_menu_and_by_a_mention_is_read_with_the_open_conversation() {
    let provider = Scripted::answering(citing);
    let (mut rt, woken) = reading_with(provider.clone());
    // Tall enough for the whole of a row's menu.
    rt.set_viewport((1200.0, 900.0), 2.0);
    settle(&mut rt, &woken);
    let open = rt.state.selection.open().unwrap();
    let subject = |rt: &rune::Runtime<App>, id| rt.state.store.message(id).unwrap().display_subject().to_owned();
    let other = crate::testing::rows(&rt.state)
        .into_iter()
        .find(|id| !rt.state.store.conversation(open).contains(id))
        .expect("the inboxes hold other mail");

    crate::testing::right_click(&mut rt, &woken, &format!("message-{}", other.0));
    click(&mut rt, &woken, "reader-menu-assistant");
    assert!(on_screen(&rt, "assistant"), "the panel opens beside the mail");
    assert!(on_screen(&rt, "assistant-source-1") && !on_screen(&rt, "assistant-source-2"));
    assert_eq!(rt.state.selection.open(), Some(open), "the open message stays open");

    // A mention finds mail by the people the person writes with, as the calendar's guests are.
    crate::testing::type_text(&mut rt, "@ploy");
    settle(&mut rt, &woken);
    assert!(on_screen(&rt, "assistant-adding-content"));
    assert!(shows(&rt, "Mail with Ploy Srisuk"));
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt, &woken);
    assert!(on_screen(&rt, "assistant-source-2"), "Return added the mail");
    assert!(provider.sent().is_empty(), "and asked nothing");

    click(&mut rt, &woken, "assistant-starter-summarize");
    let [sent] = provider.sent().try_into().unwrap();
    let asked = String::from_utf8_lossy(&sent.body).into_owned();
    // Each under its heading; a subject is written into the request as JSON writes it.
    for title in [subject(&rt, open), subject(&rt, other), "Mail with Ploy Srisuk".to_owned()] {
        let heading = format!("## {} (", title.replace('"', "\\\""));
        assert!(asked.contains(&heading), "{title}: {asked}");
    }
}

#[test]
fn a_row_carried_from_the_list_onto_the_panel_is_read_with_the_open_conversation() {
    let (mut rt, woken) = reading_with(Scripted::answering(citing));
    click(&mut rt, &woken, "assistant-button");
    // The pane has come in from the window's edge before anything is carried to it.
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let open = rt.state.selection.open().unwrap();
    let other = crate::testing::rows(&rt.state)
        .into_iter()
        .find(|id| !rt.state.store.conversation(open).contains(id))
        .expect("the inboxes hold other mail");
    let middle = |rt: &rune::Runtime<App>, key: &str| {
        let ([x, y, width, height], _) = rt.presented(key).unwrap_or_else(|| panic!("{key} is on screen"));
        (x + width / 2.0, y + height / 2.0)
    };

    let (x, y) = middle(&rt, &format!("message-{}", other.0));
    let (over_x, over_y) = middle(&rt, "assistant");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 24.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(over_x, over_y);
    settle(&mut rt, &woken);
    assert!(on_screen(&rt, "assistant-taking"), "the panel says it takes the mail held over it");
    rt.pointer_up(over_x, over_y);
    settle(&mut rt, &woken);

    assert!(!on_screen(&rt, "assistant-taking"));
    assert!(on_screen(&rt, "assistant-source-1"), "the chat reads the conversation let go on it");
    assert_eq!(rt.state.selection.open(), Some(open), "the open message stays open");
}

#[test]
fn a_file_added_from_its_menu_in_the_reader_goes_to_the_provider_with_what_is_asked() {
    let provider = Scripted::answering(citing);
    let (mut rt, woken) = reading_with(provider.clone());
    settle(&mut rt, &woken);
    let file = ore_ai::files::offered(&rt.state.store, crate::testing::rows(&rt.state))
        .into_iter()
        .find(|file| file.name == "sync-notes.pdf")
        .expect("the inboxes hold the notes from the sync");
    click(&mut rt, &woken, &format!("message-{}", file.message.0));

    crate::testing::right_click(&mut rt, &woken, &format!("reader-file-{}-{}", file.message.0, file.part));
    click(&mut rt, &woken, "reader-file-menu-assistant");
    assert!(on_screen(&rt, "assistant-source-1"), "the panel opens, the file beside its conversation");
    assert!(provider.sent().is_empty(), "nothing goes until something is asked");

    click(&mut rt, &woken, "assistant-starter-summarize");
    assert!(shows(&rt, "Round two is up"), "the answer shows in the chat");
    let [sent] = provider.sent().try_into().unwrap();
    let asked = String::from_utf8_lossy(&sent.body).into_owned();
    // The file read off the disk goes whole, ahead of the words that name it.
    assert!(asked.contains(r#"{"file":{"file_data":"data:application/pdf;base64,JVBERi0"#), "{asked:.400}");
    assert!(asked.contains(r#""filename":"sync-notes.pdf"}"#));
    assert!(asked.contains("Files attached to this message, in this order: sync-notes.pdf"));
    assert!(crate::testing::told(&rt).is_empty(), "nothing was left out");
}

#[test]
fn a_message_is_translated_where_it_stands_into_the_language_the_person_reads_in() {
    let provider = Scripted::answering(openai);
    let (mut app, _) = reading(Scope::Mailbox(ore_core::fixture::WORK_INBOX));
    let vault = vault_with(Provider::OpenAi, "sk-test");
    app.assistant = Assistant::new(openai_setup(true), provider.clone(), vault, app.wake.clone());
    let open = app.selection.open().expect("the design conversation's newest message is open");
    let (mut rt, woken) = window(app);
    assert!(on_screen(&rt, "reader-translate"), "written in Thai, read in English: the whole can be translated");

    click(&mut rt, &woken, &format!("reader-message-{}-more", open.0));
    click(&mut rt, &woken, "reader-menu-translate");
    assert!(shows(&rt, "Translated to English"));
    assert!(shows(&rt, "They met on Friday."), "in place of its own words");
    let [sent] = provider.sent().try_into().unwrap();
    let asked = String::from_utf8_lossy(&sent.body).into_owned();
    assert!(asked.contains("Translate the text into English"), "{asked}");
    assert!(asked.contains("<text>\\n") && asked.contains("Composer"), "what the message says itself went: {asked}");

    click(&mut rt, &woken, &format!("reader-translation-{}-original", open.0));
    assert!(!shows(&rt, "They met on Friday."));
    assert_eq!(provider.sent().len(), 1, "its own words come back without asking");
}

#[test]
fn the_person_reads_in_the_language_they_chose_else_their_computers_else_english() {
    let (mut app, _) = reading(Scope::AllInboxes);
    assert_eq!(app.reads_in(), Language::English);
    app.system_language = Some(Language::Thai);
    assert_eq!(app.reads_in(), Language::Thai);
    assert!(app.change_ai(Change::Language(Some(Language::Japanese))));
    assert_eq!(app.reads_in(), Language::Japanese);
}

/// Scrolls Settings' page until `key` shows whole, as the person would, then clicks it.
fn click_in_settings(rt: &mut rune::Runtime<App>, woken: &std::sync::mpsc::Receiver<()>, key: &str) {
    let rect = |rt: &rune::Runtime<App>, found: &dyn Fn(&str) -> bool| {
        let element = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(found));
        element.unwrap_or_else(|| panic!("{key} shows in Settings")).rect
    };
    for _ in 0..24 {
        let [px, top, pw, ph] = rect(rt, &|found| found.starts_with("settings-page-"));
        let [_, y, _, h] = rect(rt, &|found| found == key);
        if y >= top && y + h <= top + ph {
            break;
        }
        rt.wheel(px + pw / 2.0, top + ph / 2.0, if y < top { 60.0 } else { -60.0 });
        settle(rt, woken);
    }
    click(rt, woken, key);
}

#[test]
fn a_style_is_learned_from_the_mail_an_account_sent_and_kept_as_its_own() {
    use ore_core::fixture::{PERSONAL, WORK};
    let provider = Scripted::answering(openai);
    let (mut rt, woken) = reading_with(provider.clone());
    rt.update(|app, _| app.set_up_assistant());
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Too little mail sent from this account"), "the personal account sent one message");
    click_in_settings(&mut rt, &woken, &format!("settings-ai-style-{}-learn", PERSONAL.0));
    // The page lists the provider's models as it opens: no mail goes with that.
    let asked = |provider: &Scripted| -> Vec<Request> {
        provider.sent().into_iter().filter(|sent| !sent.url.ends_with("/models")).collect()
    };
    assert!(asked(&provider).is_empty(), "nothing goes for it");

    click_in_settings(&mut rt, &woken, &format!("settings-ai-style-{}-learn", WORK.0));
    let [sent] = asked(&provider).try_into().unwrap();
    let asked = String::from_utf8_lossy(&sent.body).into_owned();
    assert!(asked.contains("<emails>\\n"), "the mail sent went, fenced: {asked}");
    assert!(asked.contains("The sync engine now resumes"), "read off the disk, whole: {asked}");
    assert!(asked.contains("Rune migration plan") || asked.contains("moving Ore to Rune"), "{asked}");
    assert!(!asked.contains("Chiang Mai"), "another account's mail stays out: {asked}");

    let work = rt.state.store.account(WORK).unwrap().email.clone();
    let personal = rt.state.store.account(PERSONAL).unwrap().email.clone();
    let setup = rt.state.assistant.setup();
    assert_eq!(setup.style(&work), "- They met on Friday.\n- Nok sends the deck.");
    assert_eq!(setup.style(&personal), "");
    assert!(on_screen(&rt, &format!("settings-ai-style-{}-guide", WORK.0)), "the guide opens to read");
    assert!(shows(&rt, "The assistant writes this way from this account."));
}

/// Ore on the mail file at `path`, once its mail is open, the assistant reaching `provider` with
/// a key for OpenAI.
fn on_file_with(
    path: &std::path::Path,
    provider: Arc<Scripted>,
) -> (rune::Runtime<App>, std::sync::mpsc::Receiver<()>) {
    let web = Arc::new(crate::app::fake_web::FakeWeb::default());
    let mut app = App::on_file(path.to_owned(), crate::app::Outside::memory(web, None));
    app.assistant =
        Assistant::new(openai_setup(true), provider, vault_with(Provider::OpenAi, "sk-test"), app.wake.clone());
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken)
}

#[test]
fn a_chat_is_kept_beside_the_mail_and_is_there_when_ore_next_opens() {
    use ore_core::{Account, Address, Body, Mailbox, MailboxId, MailboxRole, NewMessage};
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let provider = Scripted::answering(openai);
    let (mut rt, woken) = on_file_with(&path, provider.clone());
    let (home, inbox) = (AccountId(1), MailboxId(1));
    let app = &mut rt.state;
    let account = Account::new(home, ore_core::Provider::Imap(ore_core::fixture::servers()), "me@home.example", "Me");
    app.store.add_account(account, vec![Mailbox::new(inbox, home, MailboxRole::Inbox, "INBOX")]).unwrap();
    let lunch = NewMessage {
        account: home,
        mailboxes: vec![inbox],
        from: Address::new("Ploy", "ploy@example.com").into(),
        subject: "Lunch".to_owned(),
        ..NewMessage::default()
    };
    let message = app.store.ingest(lunch).unwrap();
    app.store.set_body(message, Body::text("Noon on Friday?")).unwrap();
    app.open_scope(Scope::AllInboxes);
    app.open_message(message);
    settle(&mut rt, &woken);

    click(&mut rt, &woken, "assistant-button");
    click(&mut rt, &woken, "assistant-starter-summarize");
    assert!(shows(&rt, "They met on Friday."));
    rt.update(|app, tx| app.close(tx));

    // The next run: the chat is the conversation's, as it was left, and is gone on with.
    let (mut rt, woken) = on_file_with(&path, provider.clone());
    assert!(!rt.state.shows_pane(ore_feature_workspace::Shows::Chat));
    rt.state.open_scope(Scope::AllInboxes);
    rt.state.open_message(message);
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "assistant-button");
    assert!(shows(&rt, "They met on Friday."), "what was said shows again");
    assert!(on_screen(&rt, "assistant-history"), "and is listed among the chats kept");
    let asked = provider.sent().len();
    click(&mut rt, &woken, "assistant-field");
    rt.key(KeyEvent { key: Key::Text("Who sends the deck?".to_owned()), mods: Mods::default() });
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "assistant-ask");
    let sent = provider.sent();
    let body = String::from_utf8_lossy(&sent[asked].body).into_owned();
    assert!(body.contains("Summarize this for me.") && body.contains("Who sends the deck?"), "{body}");

    // Deleted, it is gone from the next run too.
    click(&mut rt, &woken, "assistant-history");
    click(&mut rt, &woken, "assistant-history-delete");
    rt.update(|app, tx| app.close(tx));
    let (mut rt, woken) = on_file_with(&path, provider);
    rt.state.open_scope(Scope::AllInboxes);
    rt.state.open_message(message);
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "assistant-button");
    assert!(on_screen(&rt, "assistant-starters") && !on_screen(&rt, "assistant-history"));
}
