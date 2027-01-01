use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::ai::choose_provider;
use crate::ai::model::wants_models;
use crate::ai::tests::{press_return, redraw, server_at, text_of, type_into, with};
use crate::tests::{Host, press, settle, shown};

/// Settings on AI, `provider` chosen and a key kept for it.
fn keyed(provider: Provider) -> Runtime<Host> {
    let mut rt = with(provider);
    rt.state.ai.apply(Change::Key(provider, true));
    redraw(&mut rt);
    rt
}

/// The credential store's answer to what was asked of it for `provider`, as the host brings it.
fn answered(rt: &mut Runtime<Host>, provider: Provider, done: Result<Vec<Change>, Failure>) {
    let kept = done.map(|changes| {
        for change in changes {
            rt.state.ai.apply(change);
        }
    });
    key_kept(&mut rt.state, provider, kept);
    redraw(rt);
}

fn detail(rt: &Runtime<Host>) -> String {
    text_of(rt, "settings-ai-key-detail").expect("the key's row shows")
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

    answered(&mut rt, Provider::Claude, Ok(vec![Change::Key(Provider::Claude, true)]));
    assert!(shown(&rt, "settings-ai-key-remove"));
    assert!(!shown(&rt, "settings-ai-key-page"));
    assert_eq!(wants_models(&rt.state), Some(Provider::Claude), "the models list with the key");
}

#[test]
fn an_empty_key_is_not_sent() {
    let mut rt = with(Provider::Gemini);
    type_into(&mut rt, "settings-ai-key", "   ");
    press_return(&mut rt);
    assert!(rt.state.keys.is_empty());
}

#[test]
fn a_key_the_store_refused_says_why_and_may_be_given_again() {
    let mut rt = with(Provider::Gemini);
    type_into(&mut rt, "settings-ai-key", "key");
    rt.click("settings-ai-key-save");
    settle(&mut rt);
    answered(&mut rt, Provider::Gemini, Err(Failure::KeyUnsaved("the keychain is locked".to_owned())));
    assert_eq!(detail(&rt), "Ore couldn’t save your API key: the keychain is locked. Paste it to try again.");

    type_into(&mut rt, "settings-ai-key", "key");
    press_return(&mut rt);
    assert!(shown(&rt, "settings-ai-key-saving"));
    assert_eq!(rt.state.keys.len(), 2);
}

#[test]
fn a_key_is_removed_once_the_person_says_so() {
    let mut rt = keyed(Provider::OpenAi);
    press(&mut rt, "settings-ai-key-remove");
    assert!(shown(&rt, "settings-ai-remove-key-confirm"), "asked first");
    // Cancel is the default: Return, and Escape, keep the key.
    press_return(&mut rt);
    assert!(!shown(&rt, "settings-ai-remove-key-confirm"));
    press(&mut rt, "settings-ai-key-remove");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(!shown(&rt, "settings-ai-remove-key-confirm"));
    assert!(rt.state.settings.is_open(), "the question closes, not Settings");
    assert!(rt.state.keys.is_empty());

    press(&mut rt, "settings-ai-key-remove");
    rt.click("settings-ai-remove-key-confirm");
    settle(&mut rt);
    assert_eq!(rt.state.keys, [(Provider::OpenAi, None)]);
    assert!(!shown(&rt, "settings-ai-remove-key-confirm"));
    assert!(shown(&rt, "settings-ai-key-removing") && !shown(&rt, "settings-ai-key-saving"), "and says what it does");

    answered(&mut rt, Provider::OpenAi, Ok(vec![Change::Key(Provider::OpenAi, false)]));
    assert!(shown(&rt, "settings-ai-key"));
}

#[test]
fn a_key_that_could_not_be_removed_is_said_to_be_there_still() {
    let mut rt = keyed(Provider::OpenAi);
    remove(&mut rt.state, Provider::OpenAi);
    answered(&mut rt, Provider::OpenAi, Err(Failure::KeyUnremoved("the keychain is locked".to_owned())));
    assert_eq!(detail(&rt), "Ore couldn’t remove your API key: the keychain is locked. It’s still there.");
    assert!(shown(&rt, "settings-ai-key-remove"), "to try again");
}

#[test]
fn what_is_done_with_a_key_stays_with_its_provider_whichever_is_chosen() {
    let mut rt = with(Provider::OpenAi);
    type_into(&mut rt, "settings-ai-key", "sk-openai");
    rt.click("settings-ai-key-save");
    settle(&mut rt);

    choose_provider(&mut rt.state, Some(Provider::Claude));
    redraw(&mut rt);
    assert!(!shown(&rt, "settings-ai-key-saving"), "nothing is done with Claude's");
    type_into(&mut rt, "settings-ai-key", "sk-claude");
    rt.click("settings-ai-key-save");
    settle(&mut rt);
    assert_eq!(rt.state.keys.len(), 2, "which needn't wait for the other");

    answered(&mut rt, Provider::OpenAi, Err(Failure::KeyUnsaved("the keychain is locked".to_owned())));
    assert!(shown(&rt, "settings-ai-key-saving"), "what failed wasn't Claude's");
    answered(&mut rt, Provider::Claude, Ok(vec![Change::Key(Provider::Claude, true)]));
    assert!(detail(&rt).starts_with("Saved in"));

    choose_provider(&mut rt.state, Some(Provider::OpenAi));
    redraw(&mut rt);
    assert!(detail(&rt).starts_with("Ore couldn’t save your API key"), "told where it belongs");
}

#[test]
fn another_providers_key_leaves_the_models_listed_alone() {
    let mut rt = keyed(Provider::Claude);
    rt.state.settings.ai_mut().models_sent(ore_ai::AskId(1));
    crate::models_listed(&mut rt.state, ore_ai::AskId(1), Ok(vec!["claude-x".to_owned()]));
    answered(&mut rt, Provider::OpenAi, Ok(vec![Change::Key(Provider::OpenAi, true)]));
    assert_eq!(wants_models(&rt.state), None);
}

#[test]
fn what_went_wrong_is_told_until_the_person_leaves_the_page() {
    let mut rt = keyed(Provider::OpenAi);
    remove(&mut rt.state, Provider::OpenAi);
    answered(&mut rt, Provider::OpenAi, Err(Failure::KeyUnremoved(String::new())));
    rt.state.settings.close();
    rt.state.settings.open();
    redraw(&mut rt);
    assert!(detail(&rt).starts_with("Saved in"), "{}", detail(&rt));

    // What is under way goes on meanwhile.
    remove(&mut rt.state, Provider::OpenAi);
    rt.state.settings.close();
    rt.state.settings.open();
    redraw(&mut rt);
    assert!(shown(&rt, "settings-ai-key-removing"));
}

#[test]
fn a_key_found_missing_is_asked_for_again() {
    let mut rt = keyed(Provider::OpenAi);
    rt.state.settings.ai_mut().models_sent(ore_ai::AskId(1));
    crate::models_listed(&mut rt.state, ore_ai::AskId(1), Ok(vec!["gpt-a".to_owned()]));
    assert!(key_missing(&mut rt.state, Provider::OpenAi));
    redraw(&mut rt);
    assert!(shown(&rt, "settings-ai-key") && !shown(&rt, "settings-ai-key-remove"));
    assert!(!detail(&rt).starts_with("Saved in"));
    assert_eq!(
        text_of(&rt, "settings-ai-model-detail").as_deref(),
        Some("Add your API key to choose from the models it offers."),
        "and the list waits for it"
    );
    assert!(!shown(&rt, "settings-ai-model-trigger"));
    assert!(!key_missing(&mut rt.state, Provider::OpenAi), "no news the second time");
}

#[test]
fn a_servers_key_is_asked_for_again_at_another_server() {
    let mut rt = server_at("https://openrouter.ai/api/v1");
    type_into(&mut rt, "settings-ai-key", "sk-router");
    press_return(&mut rt);
    let changes = rt.state.ai.keeping_key(Provider::Compatible);
    answered(&mut rt, Provider::Compatible, Ok(changes));
    assert!(shown(&rt, "settings-ai-key-remove"));

    let at = |rt: &mut Runtime<Host>, address: &str| {
        rt.state.settings.ai_mut().endpoint.replace_text(address.to_owned());
        crate::ai::keep_written(&mut rt.state);
        redraw(rt);
    };
    at(&mut rt, "https://openrouter.example/api/v1");
    assert!(shown(&rt, "settings-ai-key") && !shown(&rt, "settings-ai-key-remove"));
    assert_eq!(wants_models(&rt.state), Some(Provider::Compatible), "a server that needs none still works");
    at(&mut rt, "https://openrouter.ai/api/v1");
    assert!(shown(&rt, "settings-ai-key-remove"), "back at its server, it is there");
}

#[test]
fn a_server_without_an_address_takes_no_key_yet() {
    let mut rt = with(Provider::Compatible);
    assert_eq!(detail(&rt), "Enter the server’s address first: its key goes to that server alone.");
    type_into(&mut rt, "settings-ai-key", "sk-router");
    press_return(&mut rt);
    rt.click("settings-ai-key-save");
    settle(&mut rt);
    assert!(rt.state.keys.is_empty());
    assert_eq!(rt.state.settings.ai().key.text, "sk-router", "it waits in its field");
}
