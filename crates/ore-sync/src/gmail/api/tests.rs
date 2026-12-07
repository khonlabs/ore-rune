use serde_json::json;

use super::*;
use crate::google::testing::{Scripted, answer, authorization, tokens};

fn api(google: &Arc<Scripted>) -> Api {
    Api::new(google.clone(), tokens(google.clone()))
}

#[test]
fn a_request_names_the_accounts_mailbox_and_reads_what_gmail_says() {
    let google = Scripted::answering(vec![answer(200, r#"{"historyId":"7","emailAddress":"me@gmail.com"}"#)]);
    let profile: serde_json::Value = api(&google).get("/profile").unwrap().unwrap();
    assert_eq!(profile["historyId"], "7");
    let asked = google.asked();
    assert_eq!(asked[0].url, "https://gmail.googleapis.com/gmail/v1/users/me/profile");
    assert_eq!(authorization(&asked[0]), Some("Bearer token-1"));
}

#[test]
fn what_gmail_has_nothing_of_is_answered_with_nothing() {
    let google = Scripted::answering(vec![answer(404, "{}"), answer(404, "{}"), answer(204, "")]);
    let api = api(&google);
    assert_eq!(api.get::<serde_json::Value>("/messages/gone").unwrap(), None);
    assert!(!api.delete("/drafts/gone").unwrap());
    assert!(api.delete("/drafts/there").unwrap());
    assert_eq!(google.asked()[2].method, Method::Delete);
}

#[test]
fn what_goes_wrong_is_told_in_gmails_words() {
    let google = Scripted::answering(vec![answer(503, "{}"), answer(200, r#"{"messages":"#)]);
    let api = api(&google);
    assert_eq!(
        api.get::<serde_json::Value>("/profile"),
        Err(ServerError::Unavailable("Gmail isn’t answering right now (503).".to_owned()))
    );
    assert_eq!(
        api.get::<serde_json::Value>("/profile"),
        Err(ServerError::Garbled("Gmail answered in a way Ore couldn’t read.".to_owned()))
    );
}

#[test]
fn a_batch_asks_many_at_once_and_what_couldnt_be_done_meanwhile_again_on_its_own() {
    let batch = "--batch_x\r\nContent-ID: <response-0>\r\n\r\nHTTP/1.1 200 OK\r\n\r\n{\"id\":\"a\"}\r\n\
                 --batch_x\r\nContent-ID: <response-1>\r\n\r\nHTTP/1.1 404 Not Found\r\n\r\n{}\r\n\
                 --batch_x\r\nContent-ID: <response-2>\r\n\r\nHTTP/1.1 429 Too Many Requests\r\n\r\n{}\r\n\
                 --batch_x--\r\n";
    let google = Scripted::answering(vec![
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
    let google = Scripted::answering(vec![answer(503, "{}")]);
    let items = [Item::get(format!("{MAILBOX}/messages/a"))];
    assert!(matches!(api(&google).batch(&items), Err(ServerError::Unavailable(_))));
}

#[test]
fn a_message_is_uploaded_with_what_gmail_is_to_do_with_it() {
    let google = Scripted::answering(vec![answer(200, r#"{"id":"m1"}"#)]);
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
