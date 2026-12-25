use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ore_core::Secret;

use super::*;
use crate::testing::{Server, answer, client};
use crate::{Pkce, Purpose};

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
    let authorization = Authorization::with(&client(), "http://127.0.0.1:5000", Purpose::Add, "s".to_owned(), pkce);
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

/// Google has each person choose what they allow: asked for all Ore would like, it would refuse the rest.
#[test]
fn a_refresh_says_what_for_where_all_of_it_was_allowed() {
    let server = Server::answering(vec![answer(200, r#"{"access_token":"b"}"#)]);
    let all_or_nothing = Client { mail_scope: None, scopes: vec!["openid".into(), "Mail.Send".into()], ..client() };
    refresh(&server, &all_or_nothing, &Secret::new("0.AX")).unwrap();
    let body = String::from_utf8(server.asked()[0].body.clone()).unwrap();
    assert_eq!(body, "grant_type=refresh_token&refresh_token=0.AX&scope=openid%20Mail.Send&client_id=ore-desktop");
}

/// What the token server answering `status`, saying `said`, comes to.
fn refused(status: u16, said: &str) -> ServerError {
    read("Microsoft", &answer(status, said)).unwrap_err()
}

#[test]
fn a_refusal_is_told_by_its_kind_in_ores_own_words() {
    let sign_in = |why: &str| ServerError::SignInRefused(why.to_owned());
    let for_now = |why: &str| ServerError::Unavailable(why.to_owned());
    // What Microsoft writes for whoever made the app, beside each code.
    let written = r"AADSTS50076: Due to a configuration change made by your administrator, you must use multi-factor authentication to access '00000003'.\r\nTrace ID: 0000aaaa\r\nCorrelation ID: aaaa0000\r\nTimestamp: 2026-01-09 02:02:12Z";
    for (codes, told) in [
        (r#""error":"invalid_grant""#, sign_in("Microsoft has ended this sign-in.")),
        (
            r#""error":"interaction_required","suberror":"basic_action""#,
            sign_in("Microsoft wants another step from you on its page."),
        ),
        (r#""error":"login_required""#, sign_in("Microsoft wants another step from you on its page.")),
        (r#""error":"consent_required""#, sign_in("Microsoft wants you, or your organization, to allow Ore first.")),
        (
            r#""error":"invalid_grant","suberror":"consent_required""#,
            sign_in("Microsoft wants you, or your organization, to allow Ore first."),
        ),
        (
            r#""error":"unauthorized_client""#,
            for_now("Microsoft doesn’t let Ore in to this account: your organization may have to allow it."),
        ),
        (
            r#""error":"access_denied""#,
            for_now("Microsoft doesn’t let Ore in to this account: your organization may have to allow it."),
        ),
        (r#""error":"temporarily_unavailable""#, for_now("Microsoft can’t sign you in right now.")),
        (r#""error":"server_error""#, for_now("Microsoft can’t sign you in right now.")),
        (r#""error":"invalid_scope""#, for_now("Microsoft didn’t take the way Ore asked to sign in.")),
    ] {
        let said =
            format!(r#"{{{codes},"error_description":"{written}","error_codes":[50076],"trace_id":"0000aaaa"}}"#);
        assert_eq!(refused(400, &said), told, "{codes}");
    }
}

#[test]
fn only_the_token_servers_own_word_says_anything_of_the_account() {
    assert!(matches!(refused(401, "{}"), ServerError::SignInRefused(_)));
    // The client Ore is there was turned down, whoever signed in.
    for status in [400, 401] {
        let turned_down = refused(status, r#"{"error":"invalid_client","error_description":"Unauthorized"}"#);
        assert_eq!(
            turned_down,
            ServerError::Unavailable("Microsoft didn’t take the way Ore asked to sign in.".to_owned())
        );
    }
    // Nothing of the server's: a proxy's, or a network's that wants signing in to.
    for (status, said) in [(200, "<html>Sign in</html>"), (401, "<html>"), (403, ""), (408, ""), (404, "{}")] {
        let why = format!("Microsoft’s sign-in server answered {status}.");
        assert_eq!(refused(status, said), ServerError::Unavailable(why), "{said:?}");
    }
    let empty = refused(200, r#"{"token_type":"Bearer"}"#);
    assert_eq!(empty, ServerError::Unavailable("Microsoft’s sign-in server handed out no access token.".to_owned()));
}

#[test]
fn a_token_server_out_of_order_or_asked_too_much_is_so_for_now() {
    assert_eq!(refused(503, "<html>"), ServerError::Unavailable("Microsoft’s sign-in server answered 503.".to_owned()));
    assert_eq!(
        refused(500, r#"{"error":"internal_failure"}"#),
        ServerError::Unavailable("Microsoft can’t sign you in right now.".to_owned())
    );
    for said in ["", r#"{"error":"temporarily_unavailable"}"#] {
        let slow_down = "Microsoft asked Ore to slow down for a while.".to_owned();
        assert_eq!(refused(429, said), ServerError::RateLimited(slow_down));
    }
    let silent = refresh(&Server::answering(Vec::new()), &client(), &Secret::new("1//0g")).unwrap_err();
    assert!(matches!(silent, ServerError::Unavailable(_)));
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
        read("Microsoft", &answer(200, &json)).unwrap()
    };
    let outlook = tokens(r#"{"preferred_username":"nok@outlook.com","tid":"9188040d-6c67-4c5b-b112-36a304b66dad"}"#);
    assert_eq!(outlook.tenant.as_deref(), Some("9188040d-6c67-4c5b-b112-36a304b66dad"));
    assert_eq!(outlook.identity.email.as_deref(), Some("nok@outlook.com"));
    // Ore asks for nobody's profile, which Microsoft's page says the claim itself takes.
    let made_by = |maker: &str| tokens(&format!(r#"{{"iss":"{maker}"}}"#)).tenant;
    let personal = made_by("https://login.microsoftonline.com/9188040d-6c67-4c5b-b112-36a304b66dad/v2.0");
    assert_eq!(personal.as_deref(), Some("9188040d-6c67-4c5b-b112-36a304b66dad"));
    assert_eq!(made_by("https://accounts.google.com"), None);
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
