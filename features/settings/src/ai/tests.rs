use ore_ai::{AskId, Change, Language, Provider};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::Spot;
use crate::tests::{Host, element, opened, pick, settle, shown};

/// Settings open on AI.
pub(crate) fn ai() -> Runtime<Host> {
    let mut rt = opened();
    pick(&mut rt, "AI");
    assert_eq!(rt.state.settings.page(), Some(Page::Ai));
    rt
}

/// Settings open on AI, `provider` chosen.
pub(crate) fn with(provider: Provider) -> Runtime<Host> {
    let mut rt = ai();
    choose_provider(&mut rt.state, Some(provider));
    redraw(&mut rt);
    rt
}

/// Settings open on AI, the compatible server at `address` chosen.
pub(crate) fn server_at(address: &str) -> Runtime<Host> {
    let mut rt = with(Provider::Compatible);
    type_into(&mut rt, "settings-ai-endpoint", address);
    press_return(&mut rt);
    assert_eq!(rt.state.ai.endpoint, address);
    rt
}

/// Draws the window again once its state was changed from outside, as the host's answers do.
pub(crate) fn redraw(rt: &mut Runtime<Host>) {
    rt.invalidate();
    settle(rt);
}

/// Types `typed` into the field `key`, scrolled to first, as the person would, when the page runs
/// past the panel.
pub(crate) fn type_into(rt: &mut Runtime<Host>, key: &str, typed: &str) {
    crate::tests::reach(rt, key, |e| e.key.as_deref() == Some(key));
    rt.click(key);
    settle(rt);
    rt.key(KeyEvent { key: Key::Text(typed.to_owned()), mods: Mods::default() });
    settle(rt);
}

pub(crate) fn press_return(rt: &mut Runtime<Host>) {
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(rt);
}

pub(crate) fn text_of(rt: &Runtime<Host>, key: &str) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

#[test]
fn off_the_page_offers_the_provider_alone() {
    let rt = ai();
    assert!(shown(&rt, "settings-ai-provider-trigger"));
    assert!(!shown(&rt, "settings-ai-key"));
    assert!(!shown(&rt, "settings-ai-privacy"));
}

#[test]
fn an_address_no_one_should_send_to_says_why() {
    let rt = server_at("http://192.168.1.9/v1");
    assert_eq!(text_of(&rt, "settings-ai-endpoint-detail"), Some(ore_ai::EndpointProblem::NotSecure.to_string()));
    assert_eq!(model::wants_models(&rt.state), None);
}

/// A way the person leaves the page without leaving the field first: what it is, and doing it.
type Leaving = (&'static str, fn(&mut Runtime<Host>));

const LEAVING: [Leaving; 4] = [
    ("closing Settings, as quitting does", |rt| rt.update(|host, _| crate::close(host))),
    ("Escape", |rt| {
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(1.0 / 60.0);
    }),
    ("another page", |rt| pick(rt, "General")),
    ("the window sending them to a setting", |rt| {
        rt.update(|host, tx| crate::open_at(host, Spot::WindowTabs, tx));
    }),
];

#[test]
fn an_address_and_a_model_being_written_are_kept_however_the_person_leaves() {
    for (how, leave) in LEAVING {
        let mut rt = with(Provider::Compatible);
        type_into(&mut rt, "settings-ai-endpoint", "http://localhost:11434/v1");
        leave(&mut rt);
        assert_eq!(rt.state.ai.endpoint, "http://localhost:11434/v1", "{how} keeps the address at once");
        redraw(&mut rt);
        assert_eq!(rt.state.ai.endpoint, "http://localhost:11434/v1", "{how}: and once the field is gone");

        rt.state.settings.open();
        rt.state.settings.show(Page::Ai);
        redraw(&mut rt);
        type_into(&mut rt, "settings-ai-model-name", "llama3.2");
        assert_eq!(rt.state.ai.model(Provider::Compatible), "", "not while it is being written");
        leave(&mut rt);
        assert_eq!(rt.state.ai.model(Provider::Compatible), "llama3.2", "{how} keeps the model at once");
        redraw(&mut rt);
        assert_eq!(rt.state.ai.model(Provider::Compatible), "llama3.2", "{how}: and once the field is gone");
    }
}

#[test]
fn a_model_being_written_is_kept_for_the_provider_it_was_written_for() {
    let mut rt = with(Provider::OpenAi);
    type_into(&mut rt, "settings-ai-model-name", "gpt-x");
    choose_provider(&mut rt.state, Some(Provider::Claude));
    redraw(&mut rt);
    assert_eq!(rt.state.ai.model(Provider::OpenAi), "gpt-x");
    assert_eq!(rt.state.ai.model(Provider::Claude), "");
}

#[test]
fn a_key_half_written_goes_with_the_page() {
    for (how, leave) in LEAVING {
        let mut rt = with(Provider::Claude);
        type_into(&mut rt, "settings-ai-key", "sk-ant-secret");
        assert_eq!(rt.state.settings.ai().key.text, "sk-ant-secret");
        leave(&mut rt);
        assert_eq!(rt.state.settings.ai().key.text, "", "{how} leaves no secret behind");
        assert!(rt.state.keys.is_empty(), "nor saves it unasked");
    }
}

#[test]
fn switching_provider_starts_the_page_over_on_its_own_model() {
    let mut rt = with(Provider::OpenAi);
    rt.state.ai.apply(Change::Model(Provider::Claude, "claude-x".to_owned()));
    type_into(&mut rt, "settings-ai-key", "half-typed");
    choose_provider(&mut rt.state, Some(Provider::Claude));
    let page = rt.state.settings.ai();
    assert_eq!(page.key.text, "");
    assert_eq!(page.model.text, "claude-x");
    choose_provider(&mut rt.state, None);
    redraw(&mut rt);
    assert!(!shown(&rt, "settings-ai-key"));
}

#[test]
fn what_was_kept_fills_the_fields() {
    let mut setup = ore_ai::Setup::default();
    setup.apply(Change::Provider(Some(Provider::Compatible)));
    setup.apply(Change::Endpoint("https://openrouter.ai/api/v1".to_owned()));
    setup.apply(Change::Model(Provider::Compatible, "some/model".to_owned()));
    let mut page = AiPage::default();
    page.load(&setup);
    assert_eq!(page.endpoint.text, "https://openrouter.ai/api/v1");
    assert_eq!(page.model.text, "some/model");
}

#[test]
fn the_language_is_one_the_assistant_knows_or_left_to_follow_the_mail() {
    let mut rt = with(Provider::Claude);
    assert_eq!(rt.state.ai.language, None, "automatic until chosen");
    rt.click("settings-ai-language-trigger");
    settle(&mut rt);
    for named in ["Automatic", "English", "ไทย · Thai", "日本語 · Japanese"] {
        assert!(element(&rt, |e| e.text.as_deref() == Some(named)).is_some(), "{named}");
    }
    rt.click("settings-ai-language-option-th");
    settle(&mut rt);
    assert_eq!(rt.state.ai.language, Some(Language::Thai));
    assert_eq!(rt.state.settings.ai().over, None, "chosen, its menu closes");

    rt.click("settings-ai-language-trigger");
    settle(&mut rt);
    rt.click("settings-ai-language-option-auto");
    settle(&mut rt);
    assert_eq!(rt.state.ai.language, None);
}

#[test]
fn one_menu_of_the_page_is_open_at_a_time() {
    let mut rt = with(Provider::Claude);
    let page = rt.state.settings.ai_mut();
    page.toggle(Over::Providers);
    page.toggle(Over::Languages);
    assert_eq!(page.over, Some(Over::Languages));
    page.toggle(Over::Languages);
    assert_eq!(page.over, None);
    redraw(&mut rt);
    assert!(!shown(&rt, "settings-ai-language-option-th"));
}

#[test]
fn a_style_being_learned_goes_to_no_other_provider_nor_server() {
    let learning = |rt: &mut Runtime<Host>| {
        let account = rt.state.store.accounts()[0].id;
        style::learn_style(&mut rt.state, account);
    };
    let mut rt = with(Provider::OpenAi);
    learning(&mut rt);
    choose_provider(&mut rt.state, Some(Provider::OpenAi));
    assert!(rt.state.stopped.is_empty(), "the same provider goes on with it");
    choose_provider(&mut rt.state, Some(Provider::Claude));
    assert_eq!(rt.state.stopped, [AskId(1)]);

    learning(&mut rt);
    choose_provider(&mut rt.state, None);
    assert_eq!(rt.state.stopped, [AskId(1), AskId(2)], "turned off, it stops as well");

    let mut rt = server_at("http://localhost:11434/v1");
    learning(&mut rt);
    rt.state.settings.ai_mut().endpoint.replace_text("https://openrouter.ai/api/v1".to_owned());
    keep_written(&mut rt.state);
    assert_eq!(rt.state.stopped, [AskId(1)]);
}
