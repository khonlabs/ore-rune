use std::io::{Read, Write};
use std::net::TcpStream;
use std::thread;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use super::*;
use crate::form;
use crate::testing::{Server, answer, client};

/// The browser, sent back from the page as the service sends it: to the address it was given,
/// with `pairs` and the page's own state.
fn come_back(page: &str, pairs: &[(&str, &str)]) {
    let query = page.split_once('?').unwrap().1;
    let asked = form::decode(query);
    let given = |name: &str| asked.iter().find(|(key, _)| key == name).unwrap().1.clone();
    let mut pairs = pairs.to_vec();
    let state = given("state");
    pairs.push(("state", &state));
    let redirect = given("redirect_uri");
    let mut stream = TcpStream::connect(redirect.trim_start_matches("http://")).unwrap();
    write!(stream, "GET /?{} HTTP/1.1\r\n\r\n", form::encode(&pairs)).unwrap();
    stream.read_to_end(&mut Vec::new()).unwrap();
}

fn granted(claims: &str, refresh: Option<&str>) -> String {
    let id = format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims));
    let refresh = refresh.map(|token| format!(r#","refresh_token":"{token}""#)).unwrap_or_default();
    format!(r#"{{"access_token":"ya29.a","id_token":"{id}"{refresh}}}"#)
}

fn sign_in(token_server: &Server, pairs: &'static [(&'static str, &'static str)]) -> Result<Granted, SignInError> {
    let sign_in = SignIn::begin(client(), Purpose::Renew("nok@ore.example")).unwrap();
    let page = sign_in.page().to_owned();
    assert!(page.starts_with("https://accounts.example/authorize?") && page.contains("login_hint=nok%40ore.example"));
    let browser = thread::spawn(move || come_back(&page, pairs));
    let granted = sign_in.finish(token_server);
    browser.join().unwrap();
    granted
}

#[test]
fn a_sign_in_comes_back_with_who_signed_in_and_their_refresh_token() {
    let server =
        Server::answering(vec![answer(200, &granted(r#"{"email":"nok@ore.example","name":"Nok"}"#, Some("1//0g")))]);
    let granted = sign_in(&server, &[("code", "4/0Ab")]).unwrap();
    assert_eq!((granted.refresh.expose(), granted.access.expose()), ("1//0g", "ya29.a"));
    let signed_in = granted.clone().signed_in(granted.identity).unwrap();
    assert_eq!(
        signed_in,
        SignedIn {
            email: "nok@ore.example".to_owned(),
            name: Some("Nok".to_owned()),
            tenant: None,
            refresh: Secret::new("1//0g"),
        }
    );
    let traded = String::from_utf8(server.asked()[0].body.clone()).unwrap();
    assert!(traded.starts_with("grant_type=authorization_code&code=4%2F0Ab&code_verifier="), "{traded}");
    assert!(traded.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A"), "the address the page was given");
}

#[test]
fn a_sign_in_that_cant_keep_the_account_signed_in_or_say_whose_it_is_fails() {
    let server = Server::answering(vec![answer(200, &granted(r#"{"email":"nok@ore.example"}"#, None))]);
    assert_eq!(sign_in(&server, &[("code", "4/0Ab")]), Err(SignInError::NoRefreshToken));
    let server = Server::answering(vec![answer(200, &granted(r#"{"sub":"1"}"#, Some("1//0g")))]);
    let granted = sign_in(&server, &[("code", "4/0Ab")]).unwrap();
    assert!(matches!(granted.clone().signed_in(granted.identity), Err(SignInError::Refused(_))));
}

#[test]
fn a_sign_in_that_doesnt_let_ore_at_the_mail_is_none() {
    let scoped = |scope: &str| {
        let tokens = format!(r#"{{"access_token":"ya29.a","refresh_token":"1//0g","scope":"{scope}"}}"#);
        sign_in(&Server::answering(vec![answer(200, &tokens)]), &[("code", "4/0Ab")])
    };
    assert_eq!(scoped("openid calendar"), Err(SignInError::NoMail("Example")));
    assert!(scoped("calendar mail openid").is_ok());
}

#[test]
fn a_declined_answer_trades_nothing() {
    let server = Server::answering(Vec::new());
    assert_eq!(sign_in(&server, &[("error", "access_denied")]), Err(SignInError::Declined));
    assert!(server.asked().is_empty());
}

#[test]
fn a_sign_in_stopped_ends_its_wait() {
    let sign_in = SignIn::begin(client(), Purpose::Add).unwrap();
    let stopper = sign_in.stopper();
    let waiting = thread::spawn(move || sign_in.finish(&Server::answering(Vec::new())));
    stopper.stop();
    assert_eq!(waiting.join().unwrap(), Err(SignInError::Stopped));
}
