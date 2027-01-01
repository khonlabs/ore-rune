use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};

use ore_net::{FetchError, Request, Response};

use super::*;
use crate::testing::{Server, answer, client};

/// What an account signed in through the test's client stays signed in by, with `refresh`.
fn grant(refresh: Secret) -> Grant {
    Grant { client: client(), refresh }
}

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

    /// The person signed in again: `token` is kept.
    fn sign_in_again(&self, token: &str) {
        *self.0.lock().unwrap() = Some(Secret::new(token));
    }
}

impl Keep for Store {
    fn read(&self) -> Result<Grant, ServerError> {
        self.kept().map(grant).ok_or(ServerError::NoCredentials)
    }

    fn replace(&self, old: &Grant, new: &Secret) -> Result<bool, ServerError> {
        let mut kept = self.0.lock().unwrap();
        let replaces = kept.as_ref() == Some(&old.refresh);
        if replaces {
            *kept = Some(new.clone());
        }
        Ok(replaces)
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
    (AccessTokens::new(server.clone(), store.clone(), clock(&time)), server, time)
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

/// The token server turning a refresh token down.
fn turned_down() -> Response {
    answer(400, r#"{"error":"invalid_grant"}"#)
}

#[test]
fn a_refresh_token_turned_down_is_traded_once_for_all_that_asks_then() {
    let store = Store::holding("r1");
    let (tokens, server, time) = tokens(Server::answering(vec![turned_down()]), &store);
    let refused = tokens.token().unwrap_err();
    assert!(matches!(refused, ServerError::SignInRefused(_)));
    time.store(4, Ordering::SeqCst);
    assert_eq!(tokens.token(), Err(refused), "every request of the moment hears it");
    assert_eq!(server.asked().len(), 1);

    store.sign_in_again("r2");
    server.will_answer(answer(200, r#"{"access_token":"a1"}"#));
    assert_eq!(tokens.token(), Ok(Secret::new("a1")), "the person signed in again");
}

#[test]
fn a_refresh_token_turned_down_is_traded_again_as_the_account_is_tried_again() {
    let (tokens, server, time) = tokens(Server::answering(vec![turned_down()]), &Store::holding("r1"));
    let refused = tokens.token().unwrap_err();
    time.fetch_add(refused.pause_after(1).as_secs(), Ordering::SeqCst);
    server.will_answer(turned_down());
    assert_eq!(tokens.token(), Err(refused), "still turned down, as the service says anew");
    assert_eq!(server.asked().len(), 2);

    // The person gets their mail once what was wrong is right: nothing new is kept.
    time.fetch_add(10, Ordering::SeqCst);
    server.will_answer(answer(200, r#"{"access_token":"a1"}"#));
    assert_eq!(tokens.token(), Ok(Secret::new("a1")));
}

#[test]
fn a_refresh_token_turned_down_after_a_while_is_traded_once_for_all_that_waited() {
    let time = Arc::new(AtomicI64::new(0));
    let slow = time.clone();
    let server = Meanwhile::new(vec![turned_down()], move || slow.store(30, Ordering::SeqCst));
    let tokens = AccessTokens::new(server.clone(), Store::holding("r1"), clock(&time));
    let refused = tokens.token().unwrap_err();
    assert_eq!(tokens.token(), Err(refused), "it stands from when it was said, not asked for");
    assert_eq!(server.server.asked().len(), 1);
}

#[test]
fn a_clock_set_back_doesnt_have_a_refusal_stand_for_longer() {
    let (tokens, server, time) = tokens(Server::answering(vec![turned_down()]), &Store::holding("r1"));
    tokens.token().unwrap_err();
    time.store(-3600, Ordering::SeqCst);
    server.will_answer(answer(200, r#"{"access_token":"a1"}"#));
    assert_eq!(tokens.token(), Ok(Secret::new("a1")));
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

/// A token server that has `meanwhile` happen while it trades the first refresh token.
struct Meanwhile<F> {
    server: Server,
    happens: Mutex<Option<F>>,
}

impl<F: FnOnce() + Send> Meanwhile<F> {
    fn new(answers: Vec<Response>, happens: F) -> Arc<Self> {
        Arc::new(Self { server: Server::answering(answers), happens: Mutex::new(Some(happens)) })
    }
}

impl<F: FnOnce() + Send> Http for Meanwhile<F> {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        if let Some(happens) = self.happens.lock().unwrap().take() {
            happens();
        }
        self.server.send(request)
    }
}

/// The refresh token the `nth` trade asked `server` with sent.
fn traded(server: &Server, nth: usize) -> String {
    let body = String::from_utf8(server.asked()[nth].body.clone()).unwrap();
    let pairs = crate::form::decode(&body);
    pairs.into_iter().find(|(name, _)| name == "refresh_token").unwrap().1
}

#[test]
fn a_sign_in_made_while_the_one_before_is_traded_stays_and_is_traded_next() {
    let store = Store::holding("r1");
    let rotated = answer(200, r#"{"access_token":"a1","refresh_token":"r1-again"}"#);
    let renewed = answer(200, r#"{"access_token":"a2"}"#);
    let signs_in = store.clone();
    let server = Meanwhile::new(vec![rotated, renewed], move || signs_in.sign_in_again("r2"));
    let tokens = AccessTokens::new(server.clone(), store.clone(), clock(&Arc::default()));

    assert_eq!(tokens.token(), Ok(Secret::new("a1")), "good for the request that waited for it");
    assert_eq!(store.kept(), Some(Secret::new("r2")), "what the person signed in with");
    assert_eq!(tokens.token(), Ok(Secret::new("a2")), "carrying what they allowed");
    assert_eq!((traded(&server.server, 0), traded(&server.server, 1)), ("r1".to_owned(), "r2".to_owned()));
    assert_eq!(tokens.token(), Ok(Secret::new("a2")), "held while it lasts");
}

#[test]
fn an_account_removed_while_its_token_is_traded_has_no_token_after() {
    let store = Store::holding("r1");
    let rotated = answer(200, r#"{"access_token":"a1","refresh_token":"r2"}"#);
    let removed = store.clone();
    let server = Meanwhile::new(vec![rotated], move || *removed.0.lock().unwrap() = None);
    let tokens = AccessTokens::new(server, store.clone(), clock(&Arc::default()));
    tokens.token().unwrap();
    assert_eq!(store.kept(), None, "nothing of it is brought back");
    assert_eq!(tokens.token(), Err(ServerError::NoCredentials));
}

#[test]
fn a_new_refresh_token_that_couldnt_be_kept_leaves_the_old_one_in_use() {
    struct Locked;
    impl Keep for Locked {
        fn read(&self) -> Result<Grant, ServerError> {
            Ok(grant(Secret::new("r1")))
        }

        fn replace(&self, _: &Grant, _: &Secret) -> Result<bool, ServerError> {
            Err(ServerError::Unavailable("It is locked.".to_owned()))
        }
    }
    let rotated = answer(200, r#"{"access_token":"a1","refresh_token":"r2"}"#);
    let server = Arc::new(Server::answering(vec![rotated]));
    let tokens = AccessTokens::new(server.clone(), Locked, clock(&Arc::default()));
    let token = tokens.token().unwrap();
    assert_eq!(tokens.token(), Ok(token.clone()), "held all the same");
    assert!(!tokens.renewed_since(&token), "the person didn't sign in again");
    assert_eq!(server.asked().len(), 1);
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

    store.sign_in_again("r2");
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
        fn read(&self) -> Result<Grant, ServerError> {
            Err(ServerError::Garbled("The credential store answered nonsense.".to_owned()))
        }

        fn replace(&self, _: &Grant, _: &Secret) -> Result<bool, ServerError> {
            Ok(true)
        }
    }
    let server = Arc::new(Server::answering(Vec::new()));
    let tokens = AccessTokens::new(server, Unreadable, clock(&Arc::default()));
    let why = ServerError::Unavailable("The credential store answered nonsense.".to_owned());
    assert_eq!(tokens.token(), Err(why));
}

#[test]
fn an_account_signed_in_again_through_another_client_is_asked_for_as_that_one() {
    struct Through(Arc<Mutex<&'static str>>);
    impl Keep for Through {
        fn read(&self) -> Result<Grant, ServerError> {
            let client = Client { id: (*self.0.lock().unwrap()).to_owned(), ..client() };
            Ok(Grant { client, refresh: Secret::new("r1") })
        }

        fn replace(&self, _: &Grant, _: &Secret) -> Result<bool, ServerError> {
            Ok(true)
        }
    }
    let id = Arc::new(Mutex::new("first"));
    let trades = vec![turned_down(), answer(200, r#"{"access_token":"a1"}"#)];
    let server = Arc::new(Server::answering(trades));
    let tokens = AccessTokens::new(server.clone(), Through(id.clone()), clock(&Arc::default()));
    tokens.token().unwrap_err();
    *id.lock().unwrap() = "second";
    assert_eq!(tokens.token(), Ok(Secret::new("a1")), "what one was told isn't the other's");
    let asked_as = |nth: usize| {
        let pairs = crate::form::decode(&String::from_utf8(server.asked()[nth].body.clone()).unwrap());
        pairs.into_iter().find(|(name, _)| name == "client_id").unwrap().1
    };
    assert_eq!((asked_as(0), asked_as(1)), ("first".to_owned(), "second".to_owned()));
}

#[test]
fn a_trade_that_gets_no_answer_holds_up_the_accounts_requests_for_no_longer_than_a_minute() {
    let (tokens, server, _) = tokens(Server::answering(Vec::new()), &Store::holding("r1"));
    tokens.token().unwrap_err();
    assert!(server.asked()[0].quiet <= std::time::Duration::from_secs(60));
}
