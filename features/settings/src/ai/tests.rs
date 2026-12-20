use ore_ai::{AskId, Change, Failure, Language, Provider};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::tests::{Host, element, opened, pick, settle, shown};

/// Settings open on AI.
fn ai() -> Runtime<Host> {
    let mut rt = opened();
    pick(&mut rt, "AI");
    assert_eq!(rt.state.settings.page(), Some(Page::Ai));
    rt
}

/// Settings open on AI, `provider` chosen.
fn with(provider: Provider) -> Runtime<Host> {
    let mut rt = ai();
    choose_provider(&mut rt.state, Some(provider));
    redraw(&mut rt);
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

pub(crate) fn text_of(rt: &Runtime<Host>, key: &str) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

#[test]
fn off_the_page_offers_the_provider_alone() {
    let rt = ai();
    assert!(shown(&rt, "settings-ai-provider-trigger"));
    assert!(!shown(&rt, "settings-ai-key"));
    assert!(!shown(&rt, "settings-ai-privacy"));
    assert_eq!(wants_models(&rt.state), None, "nothing is listed for no provider");
}

#[test]
fn a_provider_asks_for_its_key_and_says_where_to_get_one() {
    let mut rt = with(Provider::OpenAi);
    assert_eq!(rt.state.ai.provider, Some(Provider::OpenAi));
    assert!(shown(&rt, "settings-ai-key"));
    assert!(shown(&rt, "settings-ai-privacy"));
    assert!(!shown(&rt, "settings-ai-endpoint"), "OpenAI's address is its own");
    assert_eq!(wants_models(&rt.state), None, "no key, nothing to list with");

    rt.click("settings-ai-key-page");
    settle(&mut rt);
    assert_eq!(rt.state.links, ["https://platform.openai.com/api-keys"]);
}

#[test]
fn a_key_goes_to_the_credential_store_and_leaves_its_field() {
    let mut rt = with(Provider::Claude);
    type_into(&mut rt, "settings-ai-key", "  sk-ant-secret ");
    rt.click("settings-ai-key-save");
    settle(&mut rt);
    assert_eq!(rt.state.keys, [(Provider::Claude, Some("sk-ant-secret".to_owned()))]);
    assert_eq!(rt.state.settings.ai().key.text, "", "the field holds the key no longer");
    assert!(shown(&rt, "settings-ai-key-saving"));

    // The host keeps it, and says so.
    rt.state.ai.apply(Change::Key(Provider::Claude, true));
    assert!(key_kept(&mut rt.state, AskId(1), Ok(())));
    redraw(&mut rt);
    assert!(shown(&rt, "settings-ai-key-remove"));
    assert!(!shown(&rt, "settings-ai-key-page"));
    assert_eq!(wants_models(&rt.state), Some(Provider::Claude), "the models list with the key");
}

#[test]
fn an_empty_key_is_not_sent() {
    let mut rt = with(Provider::Gemini);
    type_into(&mut rt, "settings-ai-key", "   ");
    keep_key(&mut rt.state, Provider::Gemini);
    assert!(rt.state.keys.is_empty());
}

#[test]
fn a_key_the_store_refused_says_why() {
    let mut rt = with(Provider::Gemini);
    type_into(&mut rt, "settings-ai-key", "key");
    rt.click("settings-ai-key-save");
    settle(&mut rt);
    let refused = Failure::Keychain("the keychain is locked".to_owned());
    assert!(!key_kept(&mut rt.state, AskId(7), Err(refused.clone())), "not the request awaited");
    assert!(key_kept(&mut rt.state, AskId(1), Err(refused.clone())));
    redraw(&mut rt);
    assert_eq!(text_of(&rt, "settings-ai-key-detail"), Some(refused.to_string()));
    assert!(shown(&rt, "settings-ai-key"), "the person may try again");
}

#[test]
fn removing_the_key_forgets_it() {
    let mut rt = with(Provider::OpenAi);
    rt.state.ai.apply(Change::Key(Provider::OpenAi, true));
    redraw(&mut rt);
    rt.click("settings-ai-key-remove");
    settle(&mut rt);
    assert_eq!(rt.state.keys, [(Provider::OpenAi, None)]);
}

#[test]
fn listed_models_are_chosen_from_a_search() {
    let mut rt = with(Provider::OpenAi);
    rt.state.ai.apply(Change::Key(Provider::OpenAi, true));
    assert_eq!(wants_models(&rt.state), Some(Provider::OpenAi));
    rt.state.settings.ai_mut().models_sent(AskId(3));
    assert_eq!(wants_models(&rt.state), None, "listing already");
    redraw(&mut rt);
    assert!(shown(&rt, "settings-ai-models-loading"));

    assert!(!models_listed(&mut rt.state, AskId(2), Ok(vec!["stale".to_owned()])));
    assert!(models_listed(&mut rt.state, AskId(3), Ok(vec!["gpt-a".to_owned(), "gpt-b".to_owned()])));
    redraw(&mut rt);
    assert!(shown(&rt, "settings-ai-model-trigger"));
    choose_model(&mut rt.state, Provider::OpenAi, "gpt-b");
    assert_eq!(rt.state.ai.model(Provider::OpenAi), "gpt-b");
    assert!(rt.state.ai.ready().is_some(), "the assistant is ready");
}

#[test]
fn a_listing_that_failed_lets_the_model_be_typed_and_tried_again() {
    let mut rt = with(Provider::Compatible);
    type_into(&mut rt, "settings-ai-endpoint", "http://localhost:11434/v1");
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.state.ai.endpoint, "http://localhost:11434/v1");
    assert_eq!(wants_models(&rt.state), Some(Provider::Compatible), "a local server needs no key");

    rt.state.settings.ai_mut().models_sent(AskId(1));
    models_listed(&mut rt.state, AskId(1), Err(Failure::NoModel("Not Found".to_owned())));
    redraw(&mut rt);
    assert!(shown(&rt, "settings-ai-model-name"));
    assert!(shown(&rt, "settings-ai-models-again"));
    type_into(&mut rt, "settings-ai-model-name", "llama3.2");
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.state.ai.model(Provider::Compatible), "llama3.2");

    rt.click("settings-ai-models-again");
    settle(&mut rt);
    assert_eq!(wants_models(&rt.state), Some(Provider::Compatible));
}

#[test]
fn an_address_no_one_should_send_to_says_why() {
    let mut rt = with(Provider::Compatible);
    type_into(&mut rt, "settings-ai-endpoint", "http://192.168.1.9/v1");
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(text_of(&rt, "settings-ai-endpoint-detail"), Some(ore_ai::EndpointProblem::NotSecure.to_string()));
    assert_eq!(wants_models(&rt.state), None);
}

#[test]
fn changing_the_address_lists_again() {
    let mut rt = with(Provider::Compatible);
    rt.state.ai.apply(Change::Endpoint("http://localhost:1234/v1".to_owned()));
    rt.state.settings.ai_mut().models_sent(AskId(1));
    models_listed(&mut rt.state, AskId(1), Ok(vec!["a".to_owned()]));
    rt.state.settings.ai_mut().endpoint.replace_text("http://localhost:11434/v1".to_owned());
    keep_endpoint(&mut rt.state);
    assert_eq!(wants_models(&rt.state), Some(Provider::Compatible));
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
fn the_models_are_wanted_only_while_the_page_shows() {
    let mut rt = with(Provider::Gemini);
    rt.state.ai.apply(Change::Key(Provider::Gemini, true));
    assert!(wants_models(&rt.state).is_some());
    pick(&mut rt, "General");
    assert_eq!(wants_models(&rt.state), None);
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
    assert_eq!(rt.state.settings.ai().menu, None, "chosen, its menu closes");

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
    page.toggle(Menu::Provider);
    page.toggle(Menu::Language);
    assert_eq!(page.menu, Some(Menu::Language));
    page.toggle(Menu::Language);
    assert_eq!(page.menu, None);
    redraw(&mut rt);
    assert!(!shown(&rt, "settings-ai-language-option-th"));
}
