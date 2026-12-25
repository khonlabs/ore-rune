use ore_core::Secret;

use super::*;
use crate::testing::client;

fn sign_in() -> Authorization {
    sign_in_for(Purpose::Renew("nok@ore.example"))
}

fn sign_in_for(purpose: Purpose) -> Authorization {
    let pkce = Pkce::from_verifier(Secret::new("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"));
    Authorization::with(&client(), "http://127.0.0.1:5000", purpose, "the-state".to_owned(), pkce)
}

fn query(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect()
}

#[test]
fn the_page_is_asked_for_a_code_against_the_challenge() {
    assert_eq!(
        sign_in().url(),
        "https://accounts.example/authorize?client_id=ore-desktop&redirect_uri=http%3A%2F%2F127.0.0.1%3A5000\
         &response_type=code&scope=openid%20mail&code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM\
         &code_challenge_method=S256&state=the-state&login_hint=nok%40ore.example"
    );
}

#[test]
fn an_account_added_is_chosen_on_the_page_and_one_renewed_is_offered_as_it_is() {
    let asked = |purpose| {
        let page = sign_in_for(purpose);
        let pairs = form::decode(page.url().split_once('?').unwrap().1);
        let of = |name: &str| pairs.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone());
        (of("prompt"), of("login_hint"))
    };
    assert_eq!(asked(Purpose::Add), (Some("select_account".to_owned()), None));
    assert_eq!(asked(Purpose::Renew("nok@ore.example")), (None, Some("nok@ore.example".to_owned())));
}

#[test]
fn each_sign_in_has_its_own_state_and_proof() {
    let (one, other) = (
        Authorization::new(&client(), "http://127.0.0.1:1", Purpose::Add),
        Authorization::new(&client(), "http://127.0.0.1:1", Purpose::Add),
    );
    assert_ne!(one.state, other.state);
    assert_ne!(one.pkce(), other.pkce());
}

#[test]
fn the_code_comes_back_with_the_state_the_page_was_given() {
    let answered = sign_in().answer(&query(&[("state", "the-state"), ("code", "4/0Ab")]));
    assert_eq!(answered, Some(Ok("4/0Ab".to_owned())));
    let codeless = sign_in().answer(&query(&[("state", "the-state")]));
    assert!(matches!(codeless, Some(Err(SignInError::Refused(_)))));
}

#[test]
fn an_answer_to_another_sign_in_or_none_isnt_this_ones() {
    for another in [
        &[("state", "other"), ("code", "4/0Ab")][..],
        &[("state", "other"), ("error", "access_denied")],
        &[("code", "4/0Ab")],
        &[],
    ] {
        assert_eq!(sign_in().answer(&query(another)), None, "{another:?}");
    }
}

#[test]
fn a_person_who_says_no_declines_and_a_service_that_says_no_is_told_in_ores_own_words() {
    assert_eq!(
        sign_in().answer(&query(&[("error", "access_denied"), ("state", "the-state")])),
        Some(Err(SignInError::Declined))
    );
    let written = "AADSTS65005: The app needs access to a service.\r\nTrace ID: 0000aaaa";
    for (error, told) in [
        ("consent_required", "Example wants you, or your organization, to allow Ore first."),
        ("interaction_required", "Example wants another step from you on its page."),
        ("unauthorized_client", "Example doesn’t let Ore in to this account: your organization may have to allow it."),
        ("server_error", "Example can’t sign you in right now."),
        ("invalid_scope", "Example didn’t take the way Ore asked to sign in."),
    ] {
        let refused = sign_in().answer(&query(&[("error", error), ("error_description", written)]));
        assert_eq!(refused.unwrap().unwrap_err().to_string(), told);
    }
}
