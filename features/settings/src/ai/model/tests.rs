use ore_ai::{AskId, Change, Failure, Provider};
use rune::Runtime;

use super::*;
use crate::ai::keep_written;
use crate::ai::tests::{ai, press_return, redraw, server_at, text_of, type_into, with};
use crate::tests::{Host, pick, press, reach, shown};

/// Settings on AI, `provider` chosen with a key kept, its models listed as `listed` says.
fn listing(provider: Provider, listed: Result<Vec<&str>, Failure>) -> Runtime<Host> {
    let mut rt = with(provider);
    rt.state.ai.apply(Change::Key(provider, true));
    list(&mut rt, listed);
    rt
}

/// Lists the models the page wants, as the host does, `listed` what comes of it.
fn list(rt: &mut Runtime<Host>, listed: Result<Vec<&str>, Failure>) {
    assert!(wants_models(&rt.state).is_some());
    let ask = rt.state.ask();
    rt.state.settings.ai_mut().models_sent(ask);
    let listed = listed.map(|models| models.into_iter().map(str::to_owned).collect());
    assert!(models_listed(&mut rt.state, ask, listed));
    redraw(rt);
}

fn detail(rt: &Runtime<Host>) -> String {
    text_of(rt, "settings-ai-model-detail").expect("the model's row shows")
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
    choose(&mut rt.state, Provider::OpenAi, "gpt-b");
    assert_eq!(rt.state.ai.model(Provider::OpenAi), "gpt-b");
    assert!(rt.state.ai.ready().is_some(), "the assistant is ready");
}

#[test]
fn nothing_is_listed_for_no_provider_nor_out_of_sight() {
    assert_eq!(wants_models(&ai().state), None);

    let mut rt = with(Provider::Gemini);
    rt.state.ai.apply(Change::Key(Provider::Gemini, true));
    assert!(wants_models(&rt.state).is_some());
    pick(&mut rt, "General");
    assert_eq!(wants_models(&rt.state), None);
}

#[test]
fn a_listing_that_failed_lets_the_model_be_typed_and_listed_again() {
    let mut rt = server_at("http://localhost:11434/v1");
    assert_eq!(wants_models(&rt.state), Some(Provider::Compatible), "a local server needs no key");
    list(&mut rt, Err(Failure::Unreachable("connection refused".to_owned())));
    assert_eq!(detail(&rt), "Ore couldn’t reach the provider: connection refused. Type the model’s name instead.");
    type_into(&mut rt, "settings-ai-model-name", "llama3.2");
    press_return(&mut rt);
    assert_eq!(rt.state.ai.model(Provider::Compatible), "llama3.2");

    press(&mut rt, "settings-ai-models-again");
    assert_eq!(wants_models(&rt.state), Some(Provider::Compatible));
    list(&mut rt, Ok(Vec::new()));
    assert_eq!(detail(&rt), "It lists no models. Type the name of the one to use.");
    assert!(shown(&rt, "settings-ai-model-name") && shown(&rt, "settings-ai-models-again"));
}

#[test]
fn the_models_are_listed_anew_each_time_the_page_opens() {
    for listed in [Ok(vec!["gpt-a"]), Err(Failure::Busy(String::new()))] {
        let mut rt = listing(Provider::OpenAi, listed);
        assert_eq!(wants_models(&rt.state), None, "once while it shows");
        pick(&mut rt, "General");
        pick(&mut rt, "AI");
        assert_eq!(wants_models(&rt.state), Some(Provider::OpenAi), "another page and back");
        list(&mut rt, Err(Failure::Busy(String::new())));
        rt.update(|host, _| crate::close(host));
        rt.state.settings.open();
        assert_eq!(wants_models(&rt.state), Some(Provider::OpenAi), "or Settings closed and opened");
    }
}

#[test]
fn a_listing_says_what_went_wrong_and_what_to_do_about_it() {
    let refused = || Failure::KeyRefused("Incorrect API key provided".to_owned());
    let missing = Failure::NoModel("Not Found".to_owned());
    let unread = Failure::KeyUnread("the keychain is locked".to_owned());
    let why = [
        (
            refused(),
            "The provider didn’t accept your API key: Incorrect API key provided. Remove it above and save another.",
        ),
        (unread, "Ore couldn’t read your API key: the keychain is locked."),
        (missing, "There is no list of models at this address. Type the model’s name instead."),
        (Failure::Garbled, "Ore couldn’t read the provider’s answer. Type the model’s name instead."),
    ];
    for (why, says) in why {
        let rt = listing(Provider::OpenAi, Err(why));
        assert_eq!(detail(&rt), says);
        assert!(shown(&rt, "settings-ai-models-again"), "{says}");
    }

    let mut rt = server_at("https://api.groq.com/openai/v1");
    list(&mut rt, Err(refused()));
    assert_eq!(detail(&rt), "The server asks for an API key. Save yours above.", "it went without one");
}

#[test]
fn a_model_the_provider_no_longer_lists_is_still_used_and_said_to_be_gone() {
    let mut rt = with(Provider::Claude);
    rt.state.ai.apply(Change::Key(Provider::Claude, true));
    choose(&mut rt.state, Provider::Claude, "claude-old");
    list(&mut rt, Ok(vec!["claude-new"]));
    assert_eq!(
        detail(&rt),
        "“claude-old” isn’t on the list from Anthropic. It may still answer; if not, choose another."
    );
    assert!(rt.state.ai.ready().is_some());
    assert!(shown(&rt, "settings-ai-model-trigger"), "to choose another from");

    choose(&mut rt.state, Provider::Claude, "claude-new");
    redraw(&mut rt);
    assert!(detail(&rt).starts_with("Larger models"));
}

#[test]
fn a_long_name_leaves_the_words_beside_it_their_room() {
    let mut rt = server_at("https://api.fireworks.ai/inference/v1");
    let long = "accounts/fireworks/models/llama-v3p3-70b-instruct-extended-context";
    choose(&mut rt.state, Provider::Compatible, long);
    list(&mut rt, Ok(vec![long]));
    let [_, _, wide, _] = reach(&mut rt, "the model chosen", |e| e.key.as_deref() == Some("settings-ai-model-trigger"));
    assert!(wide <= FIELD_WIDTH, "{wide} points wide");
}

#[test]
fn changing_the_address_lists_again() {
    let mut rt = server_at("http://localhost:1234/v1");
    list(&mut rt, Ok(vec!["a"]));
    rt.state.settings.ai_mut().endpoint.replace_text("http://localhost:11434/v1".to_owned());
    keep_written(&mut rt.state);
    assert_eq!(wants_models(&rt.state), Some(Provider::Compatible));
}
