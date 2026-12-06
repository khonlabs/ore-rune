use std::sync::Mutex;

use jiff::Timestamp;
use ore_oauth::{Clock, Keep};
use serde_json::json;

use super::*;
use crate::gmail::client;

/// Google, as far as these tests go: its token server hands out a new access token at each trade
/// (`token-1`, `token-2`, …), and Gmail answers each request with the next of its answers. Out of
/// answers, it can't be reached.
struct Google {
    trades: Mutex<u32>,
    answers: Mutex<Vec<Response>>,
    asked: Mutex<Vec<Request>>,
}

impl Google {
    fn answering(answers: Vec<Response>) -> Arc<Self> {
        Arc::new(Self { trades: Mutex::new(0), answers: Mutex::new(answers), asked: Mutex::default() })
    }

    fn asked(&self) -> Vec<Request> {
        self.asked.lock().unwrap().clone()
    }

    fn trades(&self) -> u32 {
        *self.trades.lock().unwrap()
    }
}

impl Http for Google {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        if request.url == client(String::new(), None).token {
            let mut trades = self.trades.lock().unwrap();
            *trades += 1;
            return Ok(answer(200, &format!(r#"{{"access_token":"token-{trades}","expires_in":3600}}"#)));
        }
        self.asked.lock().unwrap().push(request.clone());
        let mut answers = self.answers.lock().unwrap();
        if answers.is_empty() { Err(FetchError::Unreachable("no answer".to_owned())) } else { Ok(answers.remove(0)) }
    }
}

struct Kept;

impl Keep for Kept {
    fn read(&self) -> Result<Secret, ServerError> {
        Ok(Secret::new("refresh"))
    }

    fn replace(&self, _: &Secret) -> Result<(), ServerError> {
        Ok(())
    }
}

fn api(google: &Arc<Google>) -> Api {
    let clock: Clock = Arc::new(|| Timestamp::from_second(1_800_000_000).unwrap());
    let tokens = AccessTokens::new(client("ore".to_owned(), None), google.clone(), Kept, clock);
    Api::new(google.clone(), Arc::new(tokens))
}

fn answer(status: u16, json: &str) -> Response {
    Response {
        status,
        content_type: Some("application/json; charset=UTF-8".to_owned()),
        body: json.as_bytes().to_vec(),
    }
}

fn authorization(request: &Request) -> Option<&str> {
    request.headers.iter().find(|(name, _)| *name == "Authorization").map(|(_, value)| value.as_str())
}

#[test]
fn a_request_carries_the_accounts_access_token_and_reads_what_gmail_says() {
    let google = Google::answering(vec![answer(200, r#"{"historyId":"7","emailAddress":"me@gmail.com"}"#)]);
    let profile: serde_json::Value = api(&google).get("/profile").unwrap().unwrap();
    assert_eq!(profile["historyId"], "7");
    let asked = google.asked();
    assert_eq!(asked[0].url, "https://gmail.googleapis.com/gmail/v1/users/me/profile");
    assert_eq!(authorization(&asked[0]), Some("Bearer token-1"));
}

#[test]
fn a_token_gmail_turns_down_is_traded_for_another_once() {
    let google = Google::answering(vec![answer(401, "{}"), answer(200, "{}")]);
    assert!(api(&google).get::<serde_json::Value>("/profile").unwrap().is_some());
    let asked = google.asked();
    assert_eq!(asked.iter().map(authorization).collect::<Vec<_>>(), [Some("Bearer token-1"), Some("Bearer token-2")]);
    assert_eq!(google.trades(), 2);

    let google = Google::answering(vec![answer(401, "{}"), answer(401, "{}")]);
    let refused = api(&google).get::<serde_json::Value>("/profile");
    assert!(matches!(refused, Err(ServerError::SignInRefused(_))), "{refused:?}");
    assert_eq!(google.asked().len(), 2);
}

#[test]
fn what_gmail_has_nothing_of_is_answered_with_nothing() {
    let google = Google::answering(vec![answer(404, "{}"), answer(404, "{}"), answer(204, "")]);
    let api = api(&google);
    assert_eq!(api.get::<serde_json::Value>("/messages/gone").unwrap(), None);
    assert!(!api.delete("/drafts/gone").unwrap());
    assert!(api.delete("/drafts/there").unwrap());
    assert_eq!(google.asked()[2].method, Method::Delete);
}

#[test]
fn gmail_refusals_say_what_they_mean_for_the_account() {
    let throttled =
        r#"{"error":{"code":403,"message":"User-rate limit exceeded.","errors":[{"reason":"userRateLimitExceeded"}]}}"#;
    let denied =
        r#"{"error":{"code":403,"message":"Insufficient Permission","errors":[{"reason":"insufficientPermissions"}]}}"#;
    let invalid = r#"{"error":{"code":400,"message":"Invalid query.","errors":[{"reason":"invalidArgument"}]}}"#;
    let refusals = [
        answer(429, "{}"),
        answer(403, throttled),
        answer(403, denied),
        answer(503, "<html>busy</html>"),
        answer(400, invalid),
        answer(403, r#"{"error":{"code":403,"message":"Delegation denied."}}"#),
    ];
    let google = Google::answering(refusals.to_vec());
    let api = api(&google);
    let mut errors = (0..refusals.len()).map(|_| api.get::<serde_json::Value>("/profile").unwrap_err());
    assert!(matches!(errors.next(), Some(ServerError::RateLimited(_))));
    assert!(matches!(errors.next(), Some(ServerError::RateLimited(_))));
    assert!(matches!(errors.next(), Some(ServerError::SignInRefused(_))));
    assert_eq!(errors.next(), Some(ServerError::Unavailable("Gmail isn’t answering right now (503).".to_owned())));
    assert_eq!(errors.next(), Some(ServerError::Refused("Invalid query.".to_owned())));
    assert_eq!(errors.next(), Some(ServerError::Refused("Delegation denied.".to_owned())));
    assert!(matches!(api.get::<serde_json::Value>("/profile"), Err(ServerError::Unavailable(_))));
}

#[test]
fn an_answer_that_isnt_what_was_asked_for_is_garbled() {
    #[derive(Debug, Deserialize)]
    #[expect(dead_code, reason = "Read only to fail.")]
    struct Profile {
        #[serde(rename = "historyId")]
        history: String,
    }
    let google = Google::answering(vec![answer(200, r#"{"messages":[]}"#)]);
    assert!(matches!(api(&google).get::<Profile>("/profile"), Err(ServerError::Garbled(_))));
}

#[test]
fn a_batch_asks_many_at_once_and_what_couldnt_be_done_meanwhile_again_on_its_own() {
    let batch = "--batch_x\r\nContent-ID: <response-0>\r\n\r\nHTTP/1.1 200 OK\r\n\r\n{\"id\":\"a\"}\r\n\
                 --batch_x\r\nContent-ID: <response-1>\r\n\r\nHTTP/1.1 404 Not Found\r\n\r\n{}\r\n\
                 --batch_x\r\nContent-ID: <response-2>\r\n\r\nHTTP/1.1 429 Too Many Requests\r\n\r\n{}\r\n\
                 --batch_x--\r\n";
    let google = Google::answering(vec![
        Response {
            status: 200,
            content_type: Some("multipart/mixed; boundary=batch_x".to_owned()),
            body: batch.as_bytes().to_vec(),
        },
        answer(200, r#"{"id":"c"}"#),
    ]);
    let items: Vec<Item> = ["a", "b", "c"].iter().map(|id| Item::get(format!("{MAILBOX}/messages/{id}"))).collect();
    let answered = api(&google).batch(&items).unwrap();
    assert_eq!(answered, [Some(br#"{"id":"a"}"#.to_vec()), None, Some(br#"{"id":"c"}"#.to_vec())]);
    let asked = google.asked();
    assert_eq!(asked[0].url, "https://gmail.googleapis.com/batch/gmail/v1");
    assert!(asked[0].headers.contains(&("Content-Type", "multipart/mixed; boundary==_ore_batch_0".to_owned())));
    assert!(String::from_utf8_lossy(&asked[0].body).contains("GET /gmail/v1/users/me/messages/b HTTP/1.1"));
    assert_eq!(asked[1].url, "https://gmail.googleapis.com/gmail/v1/users/me/messages/c");
    assert_eq!(authorization(&asked[1]), Some("Bearer token-1"));
}

#[test]
fn a_batch_gmail_turns_down_whole_fails_whole() {
    let google = Google::answering(vec![answer(503, "{}")]);
    let items = [Item::get(format!("{MAILBOX}/messages/a"))];
    assert!(matches!(api(&google).batch(&items), Err(ServerError::Unavailable(_))));
}

#[test]
fn a_message_is_uploaded_with_what_gmail_is_to_do_with_it() {
    let google = Google::answering(vec![answer(200, r#"{"id":"m1"}"#)]);
    let sent =
        api(&google).upload("/messages/send", &json!({ "threadId": "t1" }), b"Subject: Hi\r\n\r\nHello").unwrap();
    assert_eq!(sent, br#"{"id":"m1"}"#);
    let asked = google.asked();
    assert_eq!(
        asked[0].url,
        "https://gmail.googleapis.com/upload/gmail/v1/users/me/messages/send?uploadType=multipart"
    );
    assert!(asked[0].headers.contains(&("Content-Type", "multipart/related; boundary==_ore_batch_0".to_owned())));
    assert_eq!(
        String::from_utf8(asked[0].body.clone()).unwrap(),
        "--=_ore_batch_0\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{\"threadId\":\"t1\"}\r\n\
         --=_ore_batch_0\r\nContent-Type: message/rfc822\r\n\r\nSubject: Hi\r\n\r\nHello\r\n--=_ore_batch_0--\r\n"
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
