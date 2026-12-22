use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ore_core::Secret;

use super::*;
use crate::Pkce;
use crate::testing::{Server, answer, client};

fn id_token(claims: &str) -> String {
    format!("eyJhbGciOiJSUzI1NiJ9.{}.signature", URL_SAFE_NO_PAD.encode(claims))
}

#[test]
fn a_code_is_traded_with_its_proof_for_tokens_that_say_who_signed_in() {
    let token = id_token(r#"{"email":"nok@ore.example","name":"Nok Chaiyo","sub":"1"}"#);
    let json = format!(
        r#"{{"access_token":"ya29.a","expires_in":3599,"refresh_token":"1//0g","id_token":"{token}","token_type":"Bearer"}}"#
    );
    let server = Server::answering(vec![answer(200, &json)]);
    let pkce = Pkce::from_verifier(Secret::new("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"));
    let authorization = Authorization::with(&client(), "http://127.0.0.1:5000", None, "s".to_owned(), pkce);
    let secretive = Client { secret: Some("not-really".to_owned()), ..client() };

    let tokens = exchange(&server, &secretive, &authorization, "4/0Ab").unwrap();
    assert_eq!(tokens.access, Secret::new("ya29.a"));
    assert_eq!(tokens.lasts, SignedDuration::from_secs(3599));
    assert_eq!(tokens.refresh, Some(Secret::new("1//0g")));
    assert_eq!(
        tokens.identity,
        Identity { email: Some("nok@ore.example".to_owned()), name: Some("Nok Chaiyo".to_owned()) }
    );

    let asked = server.asked();
    assert_eq!(asked[0].url, "https://accounts.example/token");
    assert_eq!(
        String::from_utf8(asked[0].body.clone()).unwrap(),
        "grant_type=authorization_code&code=4%2F0Ab&code_verifier=dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk\
         &redirect_uri=http%3A%2F%2F127.0.0.1%3A5000&client_id=ore-desktop&client_secret=not-really"
    );
}

#[test]
fn a_refresh_trades_the_refresh_token_and_may_keep_it() {
    let server = Server::answering(vec![answer(200, r#"{"access_token":"ya29.b"}"#)]);
    let tokens = refresh(&server, &client(), &Secret::new("1//0g")).unwrap();
    assert_eq!((tokens.access, tokens.refresh), (Secret::new("ya29.b"), None));
    assert_eq!(tokens.lasts, DEFAULT_LIFETIME, "an hour, when the server doesn't say");
    assert_eq!(tokens.identity, Identity::default());
    let body = String::from_utf8(server.asked()[0].body.clone()).unwrap();
    assert_eq!(body, "grant_type=refresh_token&refresh_token=1%2F%2F0g&client_id=ore-desktop");
}

#[test]
fn a_refusal_says_whether_signing_in_again_would_help() {
    let read = |status, json| super::read(&answer(status, json)).unwrap_err();
    assert_eq!(
        read(400, r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#),
        ServerError::SignInRefused("Token has been expired or revoked.".to_owned())
    );
    assert!(matches!(read(400, r#"{"error":"interaction_required"}"#), ServerError::SignInRefused(_)));
    assert!(matches!(read(401, "{}"), ServerError::SignInRefused(_)));
    assert!(matches!(read(429, ""), ServerError::RateLimited(_)));
    assert_eq!(read(503, "<html>"), ServerError::Unavailable("The sign-in server answered 503.".to_owned()));
    assert!(matches!(read(400, r#"{"error":"temporarily_unavailable"}"#), ServerError::Unavailable(_)));
    let silent = refresh(&Server::answering(Vec::new()), &client(), &Secret::new("1//0g")).unwrap_err();
    assert!(matches!(silent, ServerError::Unavailable(_)));
}

#[test]
fn a_refusal_that_isnt_the_accounts_is_the_sign_in_server_unavailable_for_now() {
    let read = |status, said| super::read(&answer(status, said)).unwrap_err();
    // The client Ore is there was turned down, whoever signed in.
    for status in [400, 401] {
        let turned_down = read(status, r#"{"error":"invalid_client","error_description":"Unauthorized"}"#);
        assert_eq!(turned_down, ServerError::Unavailable("Unauthorized".to_owned()));
    }
    assert_eq!(
        read(400, r#"{"error":"unauthorized_client"}"#),
        ServerError::Unavailable("unauthorized_client".to_owned())
    );
    // Nothing of the server's: a proxy's, or a network's that wants signing in to.
    for (status, said) in [(200, "<html>Sign in</html>"), (401, "<html>"), (403, ""), (408, ""), (404, "{}")] {
        assert!(matches!(read(status, said), ServerError::Unavailable(_)), "{status} {said:?}");
    }
    assert!(matches!(read(200, r#"{"token_type":"Bearer"}"#), ServerError::Unavailable(_)), "no token in it");
}

#[test]
fn an_id_token_says_who_only_where_it_reads() {
    let identity = |token: &str| Claims::of(token).identity();
    let microsoft = id_token(r#"{"preferred_username":"nok@ore.example","name":"  "}"#);
    assert_eq!(identity(&microsoft), Identity { email: Some("nok@ore.example".to_owned()), name: None });
    let no_address = id_token(r#"{"preferred_username":"+66812345678"}"#);
    assert_eq!(identity(&no_address), Identity::default());
    assert_eq!(identity("garbage"), Identity::default());
    assert_eq!(identity("a.!!!.c"), Identity::default());
}

#[test]
fn an_id_token_names_the_directory_the_account_is_kept_in_where_it_says() {
    let tokens = |claims: &str| {
        let json = format!(r#"{{"access_token":"a","id_token":"{}"}}"#, id_token(claims));
        super::read(&answer(200, &json)).unwrap()
    };
    let outlook = tokens(r#"{"preferred_username":"nok@outlook.com","tid":"9188040d-6c67-4c5b-b112-36a304b66dad"}"#);
    assert_eq!(outlook.tenant.as_deref(), Some("9188040d-6c67-4c5b-b112-36a304b66dad"));
    assert_eq!(outlook.identity.email.as_deref(), Some("nok@outlook.com"));
    assert_eq!(tokens(r#"{"email":"nok@gmail.com"}"#).tenant, None);
}

#[test]
fn ending_a_grant_sends_the_token_in_the_body_and_takes_one_already_ended_as_ended() {
    let server = Server::answering(vec![answer(200, ""), answer(400, r#"{"error":"invalid_token"}"#), answer(503, "")]);
    assert_eq!(revoke(&server, &client(), &Secret::new("1//0g")), Ok(()));
    assert_eq!(revoke(&server, &client(), &Secret::new("1//0g")), Ok(()));
    assert!(matches!(revoke(&server, &client(), &Secret::new("1//0g")), Err(ServerError::Unavailable(_))));
    let asked = server.asked();
    assert_eq!(
        (asked[0].url.as_str(), asked[0].body.as_slice()),
        ("https://accounts.example/revoke", &b"token=1%2F%2F0g"[..])
    );

    let without = Client { revoke: None, ..client() };
    assert_eq!(revoke(&server, &without, &Secret::new("1//0g")), Ok(()), "nothing to end it at");
    assert_eq!(server.asked().len(), 3);
}
