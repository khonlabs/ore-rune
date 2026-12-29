use std::time::Duration;

use ore_net::{FetchError, Method};
use serde::Deserialize;

use super::testing::{Kept, Scripted, answer, authorization, kept_tokens, nothing, refusing, tokens};
use super::*;
use crate::quota::TRIES;
use crate::quota::testing::Stopwatch;

/// An API of Google's as these tests know it: 100 units a minute, as Ore spends them.
static TASKS: Service = Service {
    name: "Tasks",
    reaches: "tasks",
    allows: "keep this account’s tasks",
    budget: Budget { units: 100, window: Duration::from_secs(60) },
    host: "https://tasks.googleapis.com",
    batch: "/batch/tasks/v1",
};

fn google(api: &Arc<Scripted>) -> Google {
    Google::new(api.clone(), tokens(api.clone()), &TASKS, Stopwatch::new())
}

fn get() -> Request {
    Request::get("https://tasks.googleapis.com/tasks/v1/lists")
}

#[test]
fn a_request_carries_the_accounts_access_token() {
    let api = Scripted::answering(vec![answer(200, "{}")]);
    google(&api).send(get(), 1).unwrap();
    assert_eq!(authorization(&api.asked()[0]), Some("Bearer token-1"));
}

#[test]
fn a_token_the_api_turns_down_is_traded_for_another_once() {
    let api = Scripted::answering(vec![answer(401, "{}"), answer(200, "{}")]);
    assert_eq!(google(&api).send(get(), 1).unwrap().status, 200);
    let asked = api.asked();
    assert_eq!(asked.iter().map(authorization).collect::<Vec<_>>(), [Some("Bearer token-1"), Some("Bearer token-2")]);
    assert_eq!(api.trades(), 2);

    let api = Scripted::answering(vec![answer(401, "{}"), answer(401, "{}")]);
    let google = google(&api);
    let response = google.send(get(), 1).unwrap();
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
    let google = Google::new(api.clone(), kept_tokens(api.clone(), &kept), &TASKS, Stopwatch::new());
    assert_eq!(google.send(get(), 1).unwrap().status, 403, "nothing changed: the refusal stands");
    assert_eq!((api.asked().len(), api.trades()), (1, 1));

    kept.sign_in_again();
    assert_eq!(google.send(get(), 1).unwrap().status, 200, "the new sign-in may allow it");
    let carried: Vec<_> = api.asked().iter().map(authorization).map(Option::unwrap).map(str::to_owned).collect();
    assert_eq!(carried, ["Bearer token-1", "Bearer token-1", "Bearer token-2"]);
}

/// The way to the API, with the stopwatch it keeps its quota by.
fn timed(api: &Arc<Scripted>) -> (Google, Arc<Stopwatch>) {
    let stopwatch = Stopwatch::new();
    (Google::new(api.clone(), tokens(api.clone()), &TASKS, stopwatch.clone()), stopwatch)
}

#[test]
fn a_request_turned_down_for_asking_too_much_is_asked_again_once_the_account_may() {
    let throttled =
        r#"{"error":{"code":403,"message":"User-rate limit exceeded.","errors":[{"reason":"userRateLimitExceeded"}]}}"#;
    let api = Scripted::answering(vec![answer(429, "{}"), answer(403, throttled), answer(200, "{}")]);
    let (google, stopwatch) = timed(&api);
    assert_eq!(google.send(get(), 1).unwrap().status, 200);
    assert_eq!(api.asked().len(), 3);
    assert_eq!(stopwatch.waits(), [1, 2].map(Duration::from_secs), "twice as long the second time");

    // Taken since: the next refusal holds the account back as briefly as the first.
    let api = Scripted::answering(vec![answer(200, "{}"), answer(429, "{}"), answer(200, "{}")]);
    let (google, stopwatch) = timed(&api);
    google.send(get(), 1).unwrap();
    google.send(get(), 1).unwrap();
    assert_eq!(stopwatch.waits(), [Duration::from_secs(1)]);
}

#[test]
fn a_request_turned_down_for_asking_too_much_every_time_fails_after_the_last_try() {
    let api = Scripted::answering(vec![answer(429, "{}"); TRIES as usize + 1]);
    let (google, stopwatch) = timed(&api);
    let response = google.send(get(), 1).unwrap();
    assert_eq!(
        google.found(response),
        Err(ServerError::RateLimited("Tasks asked Ore to slow down for a while.".to_owned()))
    );
    assert_eq!(api.asked().len(), TRIES as usize);
    assert_eq!(stopwatch.waits().len(), TRIES as usize - 1);
}

/// The API turning a request down for asking too much, `until` when it says.
fn limited(until: &str) -> Response {
    refusing(429, "rateLimitExceeded", &format!("User-rate limit exceeded.  Retry after {until}"))
}

#[test]
fn an_api_that_says_when_it_may_be_asked_again_is_left_alone_until_then() {
    // The tests' clock stands at 2027-01-15T08:00:00Z.
    let in_seconds = Response { retry_after: Some(Duration::from_secs(9)), ..answer(429, "{}") };
    let api =
        Scripted::answering(vec![limited("2027-01-15T08:00:40Z"), answer(200, "{}"), in_seconds, answer(200, "{}")]);
    let (google, stopwatch) = timed(&api);
    assert_eq!(google.send(get(), 1).unwrap().status, 200);
    assert_eq!(google.send(get(), 1).unwrap().status, 200);
    assert_eq!(stopwatch.waits(), [40, 9].map(Duration::from_secs));

    let api = Scripted::answering(vec![limited("2027-01-15T07:59:00Z"), answer(200, "{}")]);
    let (google, stopwatch) = timed(&api);
    google.send(get(), 1).unwrap();
    assert_eq!(stopwatch.waits(), [Duration::from_secs(1)], "a moment gone by says nothing");
}

#[test]
fn an_api_not_to_be_asked_for_long_is_asked_nothing_more_until_then() {
    let api = Scripted::answering(vec![limited("2027-01-15T08:05:00Z"), answer(200, "{}")]);
    let (google, stopwatch) = timed(&api);
    let slow = Err(ServerError::RateLimited("Tasks asked Ore to slow down for a while.".to_owned()));
    assert_eq!(google.send(get(), 1), slow);
    assert_eq!(google.send(get(), 1), slow);
    assert_eq!((api.asked().len(), stopwatch.waits().len()), (1, 0), "asked once, and waited out by no one");
    stopwatch.pass(Duration::from_secs(5 * 60));
    assert_eq!(google.send(get(), 1).unwrap().status, 200);

    // An hour by this computer's clock, which may be an hour behind.
    let api = Scripted::answering(vec![limited("2027-01-15T09:00:00Z"), answer(200, "{}")]);
    let (google, stopwatch) = timed(&api);
    assert_eq!(google.send(get(), 1), slow);
    stopwatch.pass(LONGEST_ASKED);
    assert_eq!(google.send(get(), 1).unwrap().status, 200, "tried before long");
}

#[test]
fn an_account_that_sent_too_much_mail_is_held_back_from_nothing_else() {
    let sent = refusing(
        429,
        "rateLimitExceeded",
        "User-rate limit exceeded.  Retry after 2027-01-16T08:00:00Z (Mail sending)",
    );
    let api = Scripted::answering(vec![sent, answer(200, "{}")]);
    let (google, stopwatch) = timed(&api);
    let response = google.upload(get(), 1).unwrap().response;
    assert_eq!(
        google.found(response),
        Err(ServerError::RateLimited("Tasks lets this account send no more mail for now.".to_owned()))
    );
    assert_eq!(google.send(get(), 1).unwrap().status, 200);
    assert_eq!((api.asked().len(), stopwatch.waits().len()), (2, 0), "nor is it asked to send again at once");
}

#[test]
fn every_way_to_the_api_for_an_account_spends_from_one_allowance_of_its_quota() {
    let api = Scripted::answering(vec![answer(200, "{}"); 3]);
    let (google, stopwatch) = timed(&api);
    google.send(get(), 60).unwrap();
    google.clone().send(get(), 30).unwrap();
    assert!(stopwatch.waits().is_empty(), "90 of the 100 units a minute");
    google.clone().send(get(), 30).unwrap();
    assert_eq!(stopwatch.waits(), [Duration::from_secs(60)], "room once the first 60 left the minute");
}

#[test]
fn what_the_api_did_is_found_and_what_it_has_nothing_of_is_nothing() {
    let api = Scripted::answering(vec![answer(200, r#"{"id":"a"}"#), answer(204, ""), answer(404, "{}")]);
    let google = google(&api);
    let mut found = (0..3).map(|_| google.found(google.send(get(), 1).unwrap()).unwrap());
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
    assert_eq!(refusal(409, r#"{"error":{"code":409}}"#), ServerError::Refused("Tasks answered 409.".to_owned()));
}

#[test]
fn only_what_the_api_says_of_the_request_itself_refuses_it() {
    let google = google(&Scripted::answering(Vec::new()));
    let refusal = |status, body: &str| google.refusal(status, body.as_bytes());
    let policy = r#"{"error":{"code":403,"message":"The domain administrators have disabled Tasks apps.",
        "errors":[{"reason":"domainPolicy"}]}}"#;
    assert_eq!(
        refusal(403, policy),
        ServerError::Unavailable("The domain administrators have disabled Tasks apps.".to_owned()),
        "none of the account's changes would be made, and signing in again wouldn't have them made"
    );
    let disabled =
        r#"{"error":{"code":403,"message":"Tasks API has not been used.","details":[{"reason":"SERVICE_DISABLED"}]}}"#;
    assert_eq!(refusal(403, disabled), ServerError::Unavailable("Tasks API has not been used.".to_owned()));

    let aborted = r#"{"error":{"code":409,"message":"The operation was aborted.","status":"ABORTED"}}"#;
    let said_before = r#"{"error":{"code":409,"message":"Aborted.","errors":[{"reason":"aborted"}]}}"#;
    assert_eq!(refusal(409, aborted), ServerError::Unavailable("The operation was aborted.".to_owned()));
    assert_eq!(refusal(409, said_before), ServerError::Unavailable("Aborted.".to_owned()), "it met another");
    let taken = r#"{"error":{"code":409,"message":"Already exists.","errors":[{"reason":"duplicate"}]}}"#;
    assert_eq!(refusal(409, taken), ServerError::Refused("Already exists.".to_owned()));

    let timeout = r#"{"error":{"code":408,"message":"Request timed out."}}"#;
    assert_eq!(refusal(408, timeout), ServerError::Unavailable("Request timed out.".to_owned()));
    for (status, said) in [(400, "<html>Blocked</html>"), (403, ""), (407, "Proxy"), (409, "{}"), (451, "{")] {
        assert!(matches!(refusal(status, said), ServerError::Unavailable(_)), "{status} {said:?} says nothing of it");
    }
    assert!(matches!(refusal(413, "<html>Too large</html>"), ServerError::Refused(_)), "it never fits");
}

#[test]
fn a_page_in_the_apis_place_is_no_answer_of_its() {
    let page = |status| Response {
        status,
        content_type: Some("text/html; charset=utf-8".to_owned()),
        retry_after: None,
        body: b"<!DOCTYPE html><title>Sign in to the network</title>".to_vec(),
    };
    let untold = |status| Response { content_type: None, ..page(status) };
    for page in [page(200), untold(200), page(404), page(403), page(401), untold(400)] {
        let api = Scripted::answering(vec![page.clone(), answer(200, "{}")]);
        let google = google(&api);
        let failed = google.send(get(), 1);
        assert!(matches!(failed, Err(ServerError::Unavailable(_))), "nothing was done: {page:?} is {failed:?}");
        google.send(get(), 1).unwrap();
        assert_eq!((api.asked().len(), api.trades()), (2, 1), "and nothing was said of the token: {page:?}");
    }

    let api = Scripted::answering(vec![page(200), page(502), nothing(204)]);
    let google = google(&api);
    assert!(
        matches!(google.upload(get(), 1), Err(SendError::TurnedBack(ServerError::Unavailable(_)))),
        "it never got there"
    );
    assert_eq!(google.upload(get(), 1).unwrap().response.status, 502, "Google's own pages say it is down");
    assert_eq!(google.upload(get(), 1).unwrap().response.status, 204, "nothing to say is an answer, whatever its kind");
}

#[test]
fn what_an_api_says_of_an_upload_is_no_page_though_it_calls_itself_one() {
    let page = |status, body: &[u8]| Response {
        status,
        content_type: Some("text/html; charset=UTF-8".to_owned()),
        retry_after: None,
        body: body.to_vec(),
    };
    let at = |place: &str, response| Progress { response, place: Some(place.to_owned()), taken: None };
    assert!(is_of_an_upload(&at("https://tasks.googleapis.com/upload/1", page(200, b""))));
    assert!(is_of_an_upload(&Progress { taken: Some(5), ..page(308, b"").into() }));
    assert!(is_of_an_upload(&page(410, b"").into()), "taken there no more");
    assert!(!is_of_an_upload(&page(200, b"").into()), "said by no one Ore asked");
    assert!(!is_of_an_upload(&at("https://wifi.example/", page(302, b""))), "a network's own sign-in");
    assert!(!is_of_an_upload(&at("https://wifi.example/", page(200, b"<html>"))));
}

#[test]
fn what_may_be_done_twice_waits_longer_for_its_answer() {
    let api = Scripted::answering(vec![answer(200, "{}"), answer(200, "{}")]);
    let google = google(&api);
    google.send(get(), 1).unwrap();
    google.upload(get(), 1).unwrap();
    let waits: Vec<_> = api.asked().iter().map(|request| request.quiet).collect();
    assert_eq!(waits, [ore_net::QUIET, ore_net::TAKING_IN], "given up on, a message sent would be in doubt");
}

#[test]
fn an_answer_that_never_came_may_have_been_done() {
    let api = Scripted::meeting(vec![
        Err(FetchError::Unanswered("reset".to_owned())),
        Err(FetchError::Unanswered("reset".to_owned())),
        Err(FetchError::TooLarge),
    ]);
    let google = google(&api);
    let lost = "Tasks’s answer never came: reset.".to_owned();
    assert_eq!(
        google.upload(Request::new(Method::Post, "https://tasks.googleapis.com/x"), 1).unwrap_err(),
        SendError::Uncertain(lost.clone())
    );
    assert_eq!(google.send(get(), 1).unwrap_err(), ServerError::Unavailable(lost));
    assert_eq!(
        google.send(get(), 1).unwrap_err(),
        ServerError::Refused("Tasks’s answer is larger than Ore reads.".to_owned())
    );
    let unreachable = google.send(get(), 1).unwrap_err();
    assert!(matches!(&unreachable, ServerError::Unavailable(why) if why.starts_with("Ore couldn’t reach Tasks: ")));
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
