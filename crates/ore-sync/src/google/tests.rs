use ore_net::{FetchError, Method};
use serde::Deserialize;

use super::testing::{Kept, Scripted, answer, authorization, kept_tokens, tokens};
use super::*;

/// An API of Google's as these tests know it.
static TASKS: Service = Service { name: "Tasks", reaches: "tasks", allows: "keep this account’s tasks" };

fn google(api: &Arc<Scripted>) -> Google {
    Google::new(api.clone(), tokens(api.clone()), &TASKS)
}

fn get() -> Request {
    Request::get("https://tasks.googleapis.com/tasks/v1/lists")
}

#[test]
fn a_request_carries_the_accounts_access_token() {
    let api = Scripted::answering(vec![answer(200, "{}")]);
    google(&api).send(get()).unwrap();
    assert_eq!(authorization(&api.asked()[0]), Some("Bearer token-1"));
}

#[test]
fn a_token_the_api_turns_down_is_traded_for_another_once() {
    let api = Scripted::answering(vec![answer(401, "{}"), answer(200, "{}")]);
    assert_eq!(google(&api).send(get()).unwrap().status, 200);
    let asked = api.asked();
    assert_eq!(asked.iter().map(authorization).collect::<Vec<_>>(), [Some("Bearer token-1"), Some("Bearer token-2")]);
    assert_eq!(api.trades(), 2);

    let api = Scripted::answering(vec![answer(401, "{}"), answer(401, "{}")]);
    let google = google(&api);
    let response = google.send(get()).unwrap();
    assert_eq!(
        google.found(response),
        Err(ServerError::SignInRefused("Google no longer lets Ore reach this account’s tasks.".to_owned()))
    );
    assert_eq!(api.asked().len(), 2);
}

#[test]
fn a_request_not_allowed_is_asked_again_only_once_the_person_signed_in_again() {
    let denied =
        r#"{"error":{"code":403,"message":"Insufficient Permission","errors":[{"reason":"insufficientPermissions"}]}}"#;
    let api = Scripted::answering(vec![answer(403, denied), answer(403, denied), answer(200, "{}")]);
    let kept = Kept::default();
    let google = Google::new(api.clone(), kept_tokens(api.clone(), &kept), &TASKS);
    assert_eq!(google.send(get()).unwrap().status, 403, "nothing changed: the refusal stands");
    assert_eq!((api.asked().len(), api.trades()), (1, 1));

    kept.sign_in_again();
    assert_eq!(google.send(get()).unwrap().status, 200, "the new sign-in may allow it");
    let carried: Vec<_> = api.asked().iter().map(authorization).map(Option::unwrap).map(str::to_owned).collect();
    assert_eq!(carried, ["Bearer token-1", "Bearer token-1", "Bearer token-2"]);
}

#[test]
fn what_the_api_did_is_found_and_what_it_has_nothing_of_is_nothing() {
    let api = Scripted::answering(vec![answer(200, r#"{"id":"a"}"#), answer(204, ""), answer(404, "{}")]);
    let google = google(&api);
    let mut found = (0..3).map(|_| google.found(google.send(get()).unwrap()).unwrap());
    assert_eq!(found.next(), Some(Some(br#"{"id":"a"}"#.to_vec())));
    assert_eq!(found.next(), Some(Some(Vec::new())));
    assert_eq!(found.next(), Some(None));
}

#[test]
fn refusals_say_what_they_mean_for_the_account_in_the_apis_words() {
    let throttled =
        r#"{"error":{"code":403,"message":"User-rate limit exceeded.","errors":[{"reason":"userRateLimitExceeded"}]}}"#;
    let denied =
        r#"{"error":{"code":403,"message":"Insufficient Permission","errors":[{"reason":"insufficientPermissions"}]}}"#;
    // Newer APIs give their reasons in `details`.
    let scope = r#"{"error":{"code":403,"message":"Request had insufficient authentication scopes.",
        "details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"ACCESS_TOKEN_SCOPE_INSUFFICIENT"}]}}"#;
    let invalid = r#"{"error":{"code":400,"message":"Invalid query.","errors":[{"reason":"invalidArgument"}]}}"#;
    let google = google(&Scripted::answering(Vec::new()));
    let refusal = |status, body: &str| google.refusal(status, body.as_bytes());
    let slow = ServerError::RateLimited("Tasks asked Ore to slow down for a while.".to_owned());
    let allow = ServerError::SignInRefused(
        "Google didn’t let Ore keep this account’s tasks: sign in again, and allow it.".to_owned(),
    );
    assert_eq!(refusal(429, "{}"), slow);
    assert_eq!(refusal(403, throttled), slow);
    assert_eq!(refusal(403, denied), allow);
    assert_eq!(refusal(403, scope), allow);
    assert_eq!(
        refusal(503, "<html>busy</html>"),
        ServerError::Unavailable("Tasks isn’t answering right now (503).".to_owned())
    );
    assert_eq!(refusal(400, invalid), ServerError::Refused("Invalid query.".to_owned()));
    assert_eq!(
        refusal(403, r#"{"error":{"code":403,"message":" Delegation denied. "}}"#),
        ServerError::Refused("Delegation denied.".to_owned())
    );
    assert_eq!(refusal(409, ""), ServerError::Refused("Tasks answered 409.".to_owned()));
}

#[test]
fn an_answer_that_never_came_may_have_been_done() {
    let api = Scripted::meeting(vec![
        Err(FetchError::Unanswered("reset".to_owned())),
        Err(FetchError::Unanswered("reset".to_owned())),
        Err(FetchError::TooLarge),
    ]);
    let google = google(&api);
    let lost = "Tasks’s answer never came: reset".to_owned();
    assert_eq!(
        google.ask(Request::new(Method::Post, "https://tasks.googleapis.com/x")).unwrap_err(),
        SendError::Uncertain(lost.clone())
    );
    assert_eq!(google.send(get()).unwrap_err(), ServerError::Unavailable(lost));
    assert_eq!(
        google.send(get()).unwrap_err(),
        ServerError::Refused("Tasks’s answer is larger than Ore reads.".to_owned())
    );
    assert!(matches!(google.send(get()), Err(ServerError::Unavailable(_))), "not asked: unreachable");
}

#[test]
fn an_answer_that_isnt_what_was_asked_for_is_garbled() {
    #[derive(Debug, Deserialize)]
    #[expect(dead_code, reason = "Read only to fail.")]
    struct List {
        id: String,
    }
    assert_eq!(
        read::<List>(&TASKS, br#"{"items":[]}"#).unwrap_err(),
        ServerError::Garbled("Tasks answered in a way Ore couldn’t read.".to_owned())
    );
}

#[test]
fn query_values_are_escaped() {
    assert_eq!(
        query(&[("q", "from:a b"), ("fields", "id,payload(headers)")]),
        "?q=from%3Aa%20b&fields=id%2Cpayload%28headers%29"
    );
    assert_eq!(query(&[]), "");
}
