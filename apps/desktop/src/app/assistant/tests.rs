use std::sync::Mutex;
use std::time::Duration;

use ore_ai::Offer;
use ore_core::Scope;
use ore_keychain::MemoryKeychain;

use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::testing::{click, reading, settle, shows, window};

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
    Ok(Response { status: 200, content_type: Some("application/json".to_owned()), body: json.as_bytes().to_vec() })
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
