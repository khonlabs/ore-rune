use std::time::Duration;

use serde_json::json;

use super::*;
use crate::google::batch;
use crate::google::testing::{Scripted, answer, authorization, refusing, tokens};
use crate::quota::TRIES;
use crate::quota::testing::Stopwatch;

fn api(google: &Arc<Scripted>) -> Api {
    Api::new(google.clone(), tokens(google.clone()), Stopwatch::new())
}

#[test]
fn a_request_names_the_accounts_mailbox_and_reads_what_gmail_says() {
    let google = Scripted::answering(vec![answer(200, r#"{"historyId":"7","emailAddress":"me@gmail.com"}"#)]);
    let profile: serde_json::Value = api(&google).get("/profile", cost::PROFILE).unwrap().unwrap();
    assert_eq!(profile["historyId"], "7");
    let asked = google.asked();
    assert_eq!(asked[0].url, "https://gmail.googleapis.com/gmail/v1/users/me/profile");
    assert_eq!(authorization(&asked[0]), Some("Bearer token-1"));
}

#[test]
fn what_gmail_has_nothing_of_is_answered_with_nothing() {
    let google = Scripted::answering(vec![answer(404, "{}"), answer(404, "{}"), answer(204, "")]);
    let api = api(&google);
    assert_eq!(api.get::<serde_json::Value>("/messages/gone", cost::MESSAGE).unwrap(), None);
    assert!(!api.delete("/drafts/gone", cost::DELETE_DRAFT).unwrap());
    assert!(api.delete("/drafts/there", cost::DELETE_DRAFT).unwrap());
    assert_eq!(google.asked()[2].method, Method::Delete);
}

#[test]
fn a_client_gmail_lets_at_no_mail_is_told_before_an_account_is_added() {
    let disabled = r#"{"error":{"code":403,"message":"Gmail API has not been used in project 1 before or it is disabled.",
        "errors":[{"reason":"accessNotConfigured"}],"status":"PERMISSION_DENIED",
        "details":[{"reason":"SERVICE_DISABLED"}]}}"#;
    let google = Scripted::answering(vec![
        answer(403, disabled),
        refusing(403, "domainPolicy", "The domain administrators have disabled Gmail apps."),
        answer(200, r#"{"historyId":"7"}"#),
        answer(503, "{}"),
        refusing(403, "rateLimitExceeded", "Slow down."),
    ]);
    let told = || shut_out(&*google, &Secret::new("ya29.a"));
    assert_eq!(told(), Some(ShutOut::SwitchedOff));
    assert_eq!(told(), Some(ShutOut::Barred));
    for what in ["let in", "down", "too fast", "out of reach"] {
        assert_eq!(told(), None, "{what}");
    }
    assert_eq!(authorization(&google.asked()[0]), Some("Bearer ya29.a"));
}

#[test]
fn what_goes_wrong_is_told_in_gmails_words() {
    let google = Scripted::answering(vec![answer(503, "{}"), answer(200, r#"{"messages":"#)]);
    let api = api(&google);
    assert_eq!(
        api.get::<serde_json::Value>("/profile", cost::PROFILE),
        Err(ServerError::Unavailable("Gmail isn’t answering right now (503).".to_owned()))
    );
    assert_eq!(
        api.get::<serde_json::Value>("/profile", cost::PROFILE),
        Err(ServerError::Garbled("Gmail answered in a way Ore couldn’t read.".to_owned()))
    );
}

/// Gmail's answer to a batch: each of its requests answered with a status and JSON, in order.
fn batch_answer(answers: &[(u16, &str)]) -> Response {
    let mut body = String::new();
    for (index, (status, json)) in answers.iter().enumerate() {
        body += &format!("--batch_x\r\nContent-ID: <response-{index}>\r\n\r\nHTTP/1.1 {status} X\r\n\r\n{json}\r\n");
    }
    body += "--batch_x--\r\n";
    Response {
        status: 200,
        content_type: Some("multipart/mixed; boundary=batch_x".to_owned()),
        retry_after: None,
        body: body.into_bytes(),
    }
}

fn messages(ids: &[&str]) -> Vec<Item> {
    ids.iter().map(|id| Item::get(format!("{MAILBOX}/messages/{id}"), cost::MESSAGE)).collect()
}

#[test]
fn a_batch_asks_many_at_once_and_what_couldnt_be_done_meanwhile_again_once_the_account_may() {
    let google = Scripted::answering(vec![
        batch_answer(&[(200, r#"{"id":"a"}"#), (404, "{}"), (429, "{}"), (500, "{}"), (401, "{}")]),
        // The token ran out while the batch ran: asked on its own, with the token there is now.
        answer(200, r#"{"id":"e"}"#),
        batch_answer(&[(200, r#"{"id":"c"}"#), (200, r#"{"id":"d"}"#)]),
    ]);
    let stopwatch = Stopwatch::new();
    let api = Api::new(google.clone(), tokens(google.clone()), stopwatch.clone());
    let answered = api.batch(&messages(&["a", "b", "c", "d", "e"])).unwrap();
    let found = |id: &str| Ok(Some(format!(r#"{{"id":"{id}"}}"#).into_bytes()));
    assert_eq!(answered, [found("a"), Ok(None), found("c"), found("d"), found("e")]);
    let asked = google.asked();
    assert_eq!(asked[0].url, "https://gmail.googleapis.com/batch/gmail/v1");
    assert!(asked[0].headers.contains(&("Content-Type", "multipart/mixed; boundary==_ore_batch_0".to_owned())));
    assert!(String::from_utf8_lossy(&asked[0].body).contains("GET /gmail/v1/users/me/messages/b HTTP/1.1"));
    assert_eq!(asked[1].url, "https://gmail.googleapis.com/gmail/v1/users/me/messages/e");
    assert_eq!(authorization(&asked[1]), Some("Bearer token-1"));
    let again = String::from_utf8_lossy(&asked[2].body).into_owned();
    assert!(again.contains("/messages/c HTTP/1.1") && again.contains("/messages/d HTTP/1.1"), "{again}");
    assert!(!again.contains("/messages/a HTTP/1.1"), "what was done isn't asked again");
    assert_eq!(stopwatch.waits(), [Duration::from_secs(1)], "asked again once the account may");
}

#[test]
fn what_gmail_keeps_turning_down_for_asking_too_much_fails_after_the_last_try() {
    let throttled = batch_answer(&[(200, r#"{"id":"a"}"#), (429, "{}")]);
    let still = batch_answer(&[(429, "{}")]);
    let mut answers = vec![throttled];
    answers.extend(std::iter::repeat_n(still, TRIES as usize - 1));
    let google = Scripted::answering(answers);
    let stopwatch = Stopwatch::new();
    let api = Api::new(google.clone(), tokens(google.clone()), stopwatch.clone());
    assert_eq!(
        api.batch(&messages(&["a", "b"])),
        Err(ServerError::RateLimited("Gmail asked Ore to slow down for a while.".to_owned()))
    );
    assert_eq!(google.asked().len(), TRIES as usize);
    assert_eq!(stopwatch.waits(), [1, 2, 4, 8, 16].map(Duration::from_secs), "twice as long each time");
}

#[test]
fn a_batch_costs_what_its_requests_do_and_waits_for_room_in_the_accounts_quota() {
    // Two batches of older mail in a row: 100 messages, 6,000 units, past what Ore spends of
    // Gmail's quota in a minute.
    let full = batch_answer(&[(200, "{}"); batch::MOST]);
    let google = Scripted::answering(vec![full; 5]);
    let stopwatch = Stopwatch::new();
    let api = Api::new(google.clone(), tokens(google.clone()), stopwatch.clone());
    let ids: Vec<String> = (0..100).map(|n| n.to_string()).collect();
    let answered = api.batch(&messages(&ids.iter().map(String::as_str).collect::<Vec<_>>())).unwrap();
    assert_eq!(answered.len(), 100);
    assert_eq!(google.asked().len(), 5);
    assert_eq!(stopwatch.waits(), [Duration::from_secs(60)], "the fifth waits for the first to leave the minute");
}

#[test]
fn what_gmail_fails_on_alone_fails_alone() {
    let refusal = r#"{"error":{"code":400,"message":"Invalid id value"}}"#;
    let google = Scripted::answering(vec![
        batch_answer(&[(200, r#"{"id":"a"}"#), (500, "{}"), (400, refusal)]),
        batch_answer(&[(500, "{}")]),
    ]);
    let stopwatch = Stopwatch::new();
    let api = Api::new(google.clone(), tokens(google.clone()), stopwatch.clone());
    let answered = api.batch(&messages(&["a", "b", "c"])).unwrap();
    assert_eq!(answered[0], Ok(Some(br#"{"id":"a"}"#.to_vec())));
    assert!(matches!(answered[1], Err(ServerError::Unavailable(_))), "{:?}", answered[1]);
    assert!(matches!(answered[2], Err(ServerError::Refused(_))), "{:?}", answered[2]);
    assert_eq!(google.asked().len(), 2, "asked once more");
    assert_eq!(stopwatch.waits(), [], "and nothing else the account asks waits for it");
}

#[test]
fn a_batch_gmail_turns_down_whole_fails_whole() {
    let google = Scripted::answering(vec![answer(503, "{}")]);
    assert!(matches!(api(&google).batch(&messages(&["a"])), Err(ServerError::Unavailable(_))));
}

#[test]
fn an_upload_is_opened_with_what_gmail_is_to_do_with_the_message() {
    let google = Scripted::answering(vec![answer(200, "")]);
    let opened = api(&google).open_upload("/messages/send", &json!({ "threadId": "t1" }), 1234, cost::SEND);
    assert!(matches!(opened, Err(ServerError::Garbled(_))), "it says nowhere to take it to: {opened:?}");
    let asked = &google.asked()[0];
    assert_eq!(asked.method, Method::Post);
    assert_eq!(asked.url, "https://gmail.googleapis.com/upload/gmail/v1/users/me/messages/send?uploadType=resumable");
    for said in [
        ("Content-Type", "application/json; charset=UTF-8"),
        ("X-Upload-Content-Type", "message/rfc822"),
        ("X-Upload-Content-Length", "1234"),
    ] {
        assert!(asked.headers.iter().any(|(name, value)| (*name, value.as_str()) == said), "{:?}", asked.headers);
    }
    assert_eq!(asked.body, br#"{"threadId":"t1"}"#);
}
