use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};

use super::*;
use crate::testing::{Server, answer, client};

/// A credential store holding one refresh token.
#[derive(Clone, Default)]
struct Store(Arc<Mutex<Option<Secret>>>);

impl Store {
    fn holding(token: &str) -> Self {
        Self(Arc::new(Mutex::new(Some(Secret::new(token)))))
    }

    fn kept(&self) -> Option<Secret> {
        self.0.lock().unwrap().clone()
    }
}

impl Keep for Store {
    fn read(&self) -> Result<Secret, ServerError> {
        self.kept().ok_or(ServerError::NoCredentials)
    }

    fn replace(&self, refresh: &Secret) -> Result<(), ServerError> {
        *self.0.lock().unwrap() = Some(refresh.clone());
        Ok(())
    }
}

/// A clock at `seconds` past the start, which a test moves on.
fn clock(seconds: &Arc<AtomicI64>) -> Clock {
    let seconds = seconds.clone();
    Arc::new(move || Timestamp::from_second(1_800_000_000 + seconds.load(Ordering::SeqCst)).unwrap())
}

fn tokens(server: Server, store: &Store) -> (AccessTokens, Arc<Server>, Arc<AtomicI64>) {
    let server = Arc::new(server);
    let time = Arc::new(AtomicI64::new(0));
    (AccessTokens::new(client(), server.clone(), store.clone(), clock(&time)), server, time)
}

#[test]
fn a_token_is_handed_out_until_shortly_before_it_runs_out() {
    let first = answer(200, r#"{"access_token":"a1","expires_in":3600}"#);
    let second = answer(200, r#"{"access_token":"a2","expires_in":3600}"#);
    let (tokens, server, time) = tokens(Server::answering(vec![first, second]), &Store::holding("r1"));
    assert_eq!(tokens.token(), Ok(Secret::new("a1")));
    time.store(3500, Ordering::SeqCst);
    assert_eq!(tokens.token(), Ok(Secret::new("a1")), "held while it lasts");
    assert_eq!(server.asked().len(), 1);
    time.store(3541, Ordering::SeqCst);
    assert_eq!(tokens.token(), Ok(Secret::new("a2")), "traded again a minute before it runs out");
    assert_eq!(server.asked().len(), 2);
}

#[test]
fn a_token_turned_down_is_traded_for_another_once() {
    let first = answer(200, r#"{"access_token":"a1"}"#);
    let second = answer(200, r#"{"access_token":"a2"}"#);
    let (tokens, server, _) = tokens(Server::answering(vec![first, second]), &Store::holding("r1"));
    let token = tokens.token().unwrap();
    tokens.rejected(&token);
    tokens.rejected(&token);
    assert_eq!(tokens.token(), Ok(Secret::new("a2")));
    tokens.rejected(&token);
    assert_eq!(tokens.token(), Ok(Secret::new("a2")), "an old token turned down changes nothing");
    assert_eq!(server.asked().len(), 2);
}

#[test]
fn a_refresh_token_turned_down_is_not_traded_again_until_another_is_kept() {
    let refused = answer(400, r#"{"error":"invalid_grant","error_description":"Token has been revoked."}"#);
    let store = Store::holding("r1");
    let (tokens, server, _) = tokens(Server::answering(vec![refused]), &store);
    let why = ServerError::SignInRefused("Token has been revoked.".to_owned());
    assert_eq!(tokens.token(), Err(why.clone()));
    assert_eq!(tokens.token(), Err(why), "every request fails at once");
    assert_eq!(server.asked().len(), 1);

    store.replace(&Secret::new("r2")).unwrap();
    server.will_answer(answer(200, r#"{"access_token":"a1"}"#));
    assert_eq!(tokens.token(), Ok(Secret::new("a1")), "the person signed in again");
}

#[test]
fn a_failure_for_now_is_asked_again_next_time() {
    let (tokens, server, _) = tokens(Server::answering(vec![answer(503, "")]), &Store::holding("r1"));
    assert!(matches!(tokens.token(), Err(ServerError::Unavailable(_))));
    server.will_answer(answer(200, r#"{"access_token":"a1"}"#));
    assert_eq!(tokens.token(), Ok(Secret::new("a1")));
}

#[test]
fn a_new_refresh_token_is_kept_in_place_of_the_old() {
    let store = Store::holding("r1");
    let rotated = answer(200, r#"{"access_token":"a1","refresh_token":"r2"}"#);
    let (tokens, _, _) = tokens(Server::answering(vec![rotated]), &store);
    tokens.token().unwrap();
    assert_eq!(store.kept(), Some(Secret::new("r2")));
}

#[test]
fn an_account_with_nothing_kept_has_no_credentials() {
    let (tokens, server, _) = tokens(Server::answering(Vec::new()), &Store::default());
    assert_eq!(tokens.token(), Err(ServerError::NoCredentials));
    assert!(server.asked().is_empty());
}

#[test]
fn a_token_not_allowed_is_let_go_once_the_person_signed_in_again() {
    let first = answer(200, r#"{"access_token":"a1"}"#);
    let store = Store::holding("r1");
    let (tokens, server, _) = tokens(Server::answering(vec![first]), &store);
    let token = tokens.token().unwrap();
    assert!(!tokens.renewed_since(&token), "nothing changed: the refusal stands");
    assert_eq!(tokens.token(), Ok(token.clone()));

    store.replace(&Secret::new("r2")).unwrap();
    server.will_answer(answer(200, r#"{"access_token":"a2"}"#));
    assert!(tokens.renewed_since(&token));
    assert_eq!(tokens.token(), Ok(Secret::new("a2")), "traded for the new sign-in");
    assert!(tokens.renewed_since(&token), "an old token: the next request carries another");
    assert_eq!(server.asked().len(), 2);
}

#[test]
fn a_token_traded_for_a_refresh_token_handed_out_in_its_place_is_from_that() {
    let store = Store::holding("r1");
    let rotated = answer(200, r#"{"access_token":"a1","refresh_token":"r2"}"#);
    let (tokens, _, _) = tokens(Server::answering(vec![rotated]), &store);
    let token = tokens.token().unwrap();
    assert!(!tokens.renewed_since(&token), "the person didn't sign in again");
}

#[test]
fn whatever_keeps_a_token_from_being_had_stops_everything() {
    // A failure of one thing alone would have each change that waits asked, refused and undone.
    let said = [
        answer(400, r#"{"error":"invalid_client"}"#),
        answer(400, r#"{"error":"unauthorized_client"}"#),
        answer(400, r#"{"error":"invalid_request"}"#),
        answer(403, "<html>Blocked</html>"),
        answer(408, ""),
        answer(200, "<html>Sign in to the network</html>"),
        answer(200, r#"{"token_type":"Bearer"}"#),
    ];
    for answer in said {
        let (tokens, server, _) = tokens(Server::answering(vec![answer.clone()]), &Store::holding("r1"));
        let error = tokens.token().unwrap_err();
        assert!(error.stops_all(), "{answer:?}: {error:?}");
        server.will_answer(super::super::testing::answer(200, r#"{"access_token":"a1"}"#));
        assert_eq!(tokens.token(), Ok(Secret::new("a1")), "and is asked again next time");
    }

    struct Unreadable;
    impl Keep for Unreadable {
        fn read(&self) -> Result<Secret, ServerError> {
            Err(ServerError::Garbled("The credential store answered nonsense.".to_owned()))
        }

        fn replace(&self, _: &Secret) -> Result<(), ServerError> {
            Ok(())
        }
    }
    let server = Arc::new(Server::answering(Vec::new()));
    let tokens = AccessTokens::new(client(), server, Unreadable, clock(&Arc::default()));
    let why = ServerError::Unavailable("The credential store answered nonsense.".to_owned());
    assert_eq!(tokens.token(), Err(why));
}

#[test]
fn a_trade_that_gets_no_answer_holds_up_the_accounts_requests_for_no_longer_than_a_minute() {
    let (tokens, server, _) = tokens(Server::answering(Vec::new()), &Store::holding("r1"));
    tokens.token().unwrap_err();
    assert!(server.asked()[0].quiet <= std::time::Duration::from_secs(60));
}
