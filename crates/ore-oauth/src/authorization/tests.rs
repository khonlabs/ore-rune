use ore_core::Secret;

use super::*;
use crate::testing::client;

fn sign_in() -> Authorization {
    let pkce = Pkce::from_verifier(Secret::new("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"));
    Authorization::with(&client(), "http://127.0.0.1:5000", Some("nok@ore.example"), "the-state".to_owned(), pkce)
}

fn answer(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect()
}

#[test]
fn the_page_is_asked_for_a_code_against_the_challenge_with_the_persons_address() {
    assert_eq!(
        sign_in().url(),
        "https://accounts.example/authorize?client_id=ore-desktop&redirect_uri=http%3A%2F%2F127.0.0.1%3A5000\
         &response_type=code&scope=openid%20mail&code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM\
         &code_challenge_method=S256&state=the-state&login_hint=nok%40ore.example"
    );
    let unhinted = Authorization::with(&client(), "http://127.0.0.1:5000", Some(""), "s".to_owned(), Pkce::new());
    assert!(!unhinted.url().contains("login_hint"));
}

#[test]
fn each_sign_in_has_its_own_state_and_proof() {
    let (one, other) = (
        Authorization::new(&client(), "http://127.0.0.1:1", None),
        Authorization::new(&client(), "http://127.0.0.1:1", None),
    );
    assert_ne!(one.state, other.state);
    assert_ne!(one.pkce(), other.pkce());
}

#[test]
fn the_code_comes_back_with_the_state_the_page_was_given() {
    assert_eq!(sign_in().code(&answer(&[("state", "the-state"), ("code", "4/0Ab")])), Ok("4/0Ab".to_owned()));
}

#[test]
fn an_answer_to_another_sign_in_or_none_is_turned_away() {
    assert_eq!(sign_in().code(&answer(&[("state", "other"), ("code", "4/0Ab")])), Err(SignInError::Mismatched));
    assert_eq!(sign_in().code(&answer(&[("code", "4/0Ab")])), Err(SignInError::Mismatched));
    assert!(matches!(sign_in().code(&answer(&[("state", "the-state")])), Err(SignInError::Refused(_))));
}

#[test]
fn a_person_who_says_no_declines_and_a_service_that_says_no_says_why() {
    assert_eq!(
        sign_in().code(&answer(&[("error", "access_denied"), ("state", "the-state")])),
        Err(SignInError::Declined)
    );
    assert_eq!(
        sign_in().code(&answer(&[("error", "invalid_scope"), ("error_description", "Unknown scope.")])),
        Err(SignInError::Refused("Unknown scope.".to_owned()))
    );
    assert_eq!(
        sign_in().code(&answer(&[("error", "server_error")])),
        Err(SignInError::Refused("server_error".to_owned()))
    );
}
