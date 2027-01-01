use super::*;

fn with(changes: impl IntoIterator<Item = Change>) -> Setup {
    let mut setup = Setup::default();
    for change in changes {
        setup.apply(change);
    }
    setup
}

#[test]
fn a_new_setup_offers_no_assistant() {
    assert_eq!(Setup::default().ready(), None);
}

#[test]
fn a_provider_with_its_key_and_model_is_ready() {
    let setup = with([
        Change::Provider(Some(Provider::Claude)),
        Change::Key(Provider::Claude, true),
        Change::Model(Provider::Claude, " claude-model ".to_owned()),
    ]);
    let ready = setup.ready().unwrap();
    assert_eq!(ready.provider, Provider::Claude);
    assert_eq!(ready.model, "claude-model");
    assert_eq!(ready.endpoint.as_str(), "https://api.anthropic.com/v1");
}

#[test]
fn a_provider_that_needs_a_key_is_unready_without_one() {
    let setup = with([Change::Model(Provider::OpenAi, "gpt".to_owned())]);
    assert_eq!(setup.readiness(Provider::OpenAi), Err(Unready::NoKey));
    assert_eq!(setup.reachable(Provider::OpenAi), Err(Unready::NoKey));
}

#[test]
fn a_provider_is_unready_without_a_model_yet_reachable_to_list_them() {
    let setup = with([Change::Key(Provider::Gemini, true)]);
    assert_eq!(setup.readiness(Provider::Gemini), Err(Unready::NoModel));
    assert!(setup.reachable(Provider::Gemini).is_ok());
}

#[test]
fn a_compatible_server_needs_no_key_but_an_address() {
    let mut setup =
        with([Change::Provider(Some(Provider::Compatible)), Change::Model(Provider::Compatible, "llama".to_owned())]);
    assert_eq!(setup.readiness(Provider::Compatible), Err(Unready::NoEndpoint(EndpointProblem::Empty)));
    setup.apply(Change::Endpoint("http://192.168.1.2/v1".to_owned()));
    assert_eq!(setup.readiness(Provider::Compatible), Err(Unready::NoEndpoint(EndpointProblem::NotSecure)));
    setup.apply(Change::Endpoint(" http://localhost:11434/v1/ ".to_owned()));
    assert_eq!(setup.endpoint, "http://localhost:11434/v1/");
    assert_eq!(setup.ready().unwrap().endpoint.as_str(), "http://localhost:11434/v1");
}

#[test]
fn each_provider_keeps_its_own_model_and_key() {
    let mut setup = with([Change::Model(Provider::OpenAi, "gpt".to_owned()), Change::Key(Provider::OpenAi, true)]);
    assert_eq!(setup.model(Provider::Gemini), "");
    assert!(!setup.has_key(Provider::Gemini));
    setup.apply(Change::Provider(Some(Provider::Gemini)));
    setup.apply(Change::Provider(Some(Provider::OpenAi)));
    assert_eq!(setup.model(Provider::OpenAi), "gpt");
    assert!(setup.has_key(Provider::OpenAi));
}

#[test]
fn applying_what_is_already_set_changes_nothing() {
    let mut setup = with([Change::Model(Provider::Claude, "claude".to_owned())]);
    assert!(!setup.apply(Change::Model(Provider::Claude, "claude ".to_owned())));
    assert!(!setup.apply(Change::Provider(None)));
    assert!(!setup.apply(Change::Key(Provider::Claude, false)));
    assert!(setup.apply(Change::Key(Provider::Claude, true)));
}

#[test]
fn forgetting_the_key_makes_the_provider_unready() {
    let mut setup = with([
        Change::Provider(Some(Provider::OpenAi)),
        Change::Key(Provider::OpenAi, true),
        Change::Model(Provider::OpenAi, "gpt".to_owned()),
    ]);
    assert!(setup.ready().is_some());
    setup.apply(Change::Key(Provider::OpenAi, false));
    assert_eq!(setup.ready(), None);
}

/// A compatible server at `address`, whose key was saved there.
fn keyed_at(address: &str) -> Setup {
    let mut setup = with([
        Change::Provider(Some(Provider::Compatible)),
        Change::Model(Provider::Compatible, "llama".to_owned()),
        Change::Endpoint(address.to_owned()),
    ]);
    for change in setup.keeping_key(Provider::Compatible) {
        setup.apply(change);
    }
    setup
}

#[test]
fn a_compatible_servers_key_is_for_the_server_it_was_saved_for_alone() {
    let mut setup = keyed_at("https://openrouter.ai/api/v1");
    assert!(setup.has_key(Provider::Compatible));
    assert!(setup.ready().unwrap().keyed);

    setup.apply(Change::Endpoint("https://openrouter.ai/api/v2".to_owned()));
    assert!(setup.has_key(Provider::Compatible), "the same server, by another path");

    for elsewhere in ["https://openrouter.example/api/v1", "https://openrouter.ai:8443/v1", "http://localhost:11434"] {
        setup.apply(Change::Endpoint(elsewhere.to_owned()));
        assert!(!setup.has_key(Provider::Compatible), "{elsewhere} has no key");
        assert!(!setup.ready().unwrap().keyed, "{elsewhere} is asked without one");
    }
    setup.apply(Change::Endpoint("no address".to_owned()));
    assert!(!setup.has_key(Provider::Compatible));

    setup.apply(Change::Endpoint("https://openrouter.ai/api/v1".to_owned()));
    assert!(setup.has_key(Provider::Compatible), "back at its server, it is there as it was");
}

#[test]
fn a_key_saved_for_another_server_takes_the_place_of_the_one_before() {
    let mut setup = keyed_at("https://openrouter.ai/api/v1");
    setup.apply(Change::Endpoint("https://api.groq.com/openai/v1".to_owned()));
    for change in setup.keeping_key(Provider::Compatible) {
        setup.apply(change);
    }
    assert!(setup.has_key(Provider::Compatible));
    setup.apply(Change::Endpoint("https://openrouter.ai/api/v1".to_owned()));
    assert!(!setup.has_key(Provider::Compatible), "its key is no longer the one kept");

    setup.apply(Change::Key(Provider::Compatible, false));
    assert_eq!(setup.key_server(), "", "forgotten with the key");
}

#[test]
fn a_key_kept_without_its_server_is_for_the_address_kept_beside_it() {
    // As an earlier Ore kept them.
    let mut setup =
        with([Change::Endpoint("https://openrouter.ai/api/v1".to_owned()), Change::Key(Provider::Compatible, true)]);
    assert!(setup.has_key(Provider::Compatible));
    setup.apply(Change::Endpoint("https://openrouter.example/v1".to_owned()));
    assert!(!setup.has_key(Provider::Compatible));
}

#[test]
fn a_providers_own_key_needs_no_server_named() {
    let setup = with([]);
    assert_eq!(setup.keeping_key(Provider::Claude), [Change::Key(Provider::Claude, true)]);
}

#[test]
fn every_provider_is_kept_by_a_name_it_is_found_by() {
    for provider in Provider::ALL {
        assert_eq!(Provider::named(provider.name()), Some(provider));
        assert_eq!(Provider::ALL[provider.index()], provider);
    }
    assert_eq!(Provider::named("chatgpt"), None);
}

#[test]
fn the_assistant_is_offered_as_far_as_it_is_set_up() {
    let mut setup = Setup::default();
    assert_eq!(setup.offer(), Offer::Off);
    setup.apply(Change::Provider(Some(Provider::Gemini)));
    assert_eq!(setup.offer(), Offer::Unready);
    setup.apply(Change::Key(Provider::Gemini, true));
    setup.apply(Change::Model(Provider::Gemini, "gemini".to_owned()));
    assert_eq!(setup.offer(), Offer::Ready);
}

#[test]
fn the_persons_language_is_theirs_to_name_and_to_take_back() {
    let mut setup = Setup::default();
    assert_eq!(setup.language, None);
    assert!(setup.apply(Change::Language(Some(Language::Thai))));
    assert!(!setup.apply(Change::Language(Some(Language::Thai))));
    assert_eq!(setup.language, Some(Language::Thai));
    assert!(setup.apply(Change::Language(None)));
}

#[test]
fn a_style_is_kept_for_its_address_whatever_its_case() {
    let mut setup = Setup::default();
    let style = |guide: &str| Change::Style { address: " Nok@Example.com".to_owned(), guide: guide.to_owned() };
    assert_eq!(setup.style("nok@example.com"), "");
    assert!(setup.apply(style("- Brief and warm\n")));
    assert!(!setup.apply(style("- Brief and warm")));
    assert_eq!(setup.style("NOK@example.com"), "- Brief and warm");
    assert_eq!(setup.style("other@example.com"), "");
    assert!(setup.apply(style("- Formal")));
    assert_eq!(setup.styles().len(), 1);
    assert!(setup.apply(style("  ")));
    assert!(!setup.apply(style("")));
    assert!(setup.styles().is_empty());
}
