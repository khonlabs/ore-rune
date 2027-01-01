use serde_json::json;

use super::*;
use crate::google::client;
use crate::google::testing::registered;

const MESSAGES: &str = "https://gmail.googleapis.com/gmail/v1/users/me/messages";

/// What Google says against asking `method` of `url` with `body`.
fn against(method: Method, url: &str, body: &Value) -> Option<String> {
    let (kind, body) =
        if body.is_null() { (None, Vec::new()) } else { (Some("application/json"), body.to_string().into()) };
    Asked::of(method, url, kind, &body).err()
}

#[test]
fn what_google_lets_be_asked_is() {
    let listed = format!("{MESSAGES}?q=is%3Aunread&labelIds=INBOX&labelIds=l1&maxResults=500&includeSpamTrash=true");
    assert_eq!(against(Method::Get, &listed, &Value::Null), None);
    let described = format!("{MESSAGES}/m1?format=full&fields=id,payload(headers/name,parts(mimeType,body/size))");
    assert_eq!(against(Method::Get, &described, &Value::Null), None);
    let changed = json!({ "ids": ["m1"], "addLabelIds": ["STARRED"], "removeLabelIds": [] });
    assert_eq!(against(Method::Post, &format!("{MESSAGES}/batchModify"), &changed), None);
    let opened = "https://gmail.googleapis.com/upload/gmail/v1/users/me/drafts?uploadType=resumable";
    assert_eq!(against(Method::Post, opened, &json!({ "message": { "threadId": "t1" } })), None);
}

#[test]
fn what_google_would_turn_down_is_told() {
    let listed = |query: &str| against(Method::Get, &format!("{MESSAGES}?{query}"), &Value::Null).unwrap();
    assert_eq!(listed("label=INBOX"), "it takes no label");
    assert_eq!(listed("maxResults=501"), "maxResults is never 501");
    assert_eq!(listed("includeSpamTrash=yes"), "includeSpamTrash is never yes");
    assert_eq!(listed("q=a&q=b"), "q is said twice");
    assert_eq!(listed("fields=messages(id,thread)"), "Message has no thread");
    assert_eq!(listed("fields=messages(id"), "a bracket is left open");
    assert_eq!(listed("fields=id,"), "no field is named \"\"");
    let told = |method, path: &str, body: &Value| against(method, &format!("{MESSAGES}{path}"), body).unwrap();
    assert!(told(Method::Delete, "/m1", &Value::Null).starts_with("there is no such method"));
    assert_eq!(told(Method::Get, "/m1?format=whole", &Value::Null), "format is never whole");
    assert_eq!(told(Method::Get, "/m1", &json!({})), "it takes nothing");
    assert_eq!(told(Method::Post, "/m1/modify", &json!({ "add": [] })), "ModifyMessageRequest has no add");
    assert_eq!(told(Method::Post, "/m1/modify", &json!({ "addLabelIds": "a" })), "addLabelIds is a list, not \"a\"");
    let ids = vec!["m1"; 1001];
    assert_eq!(told(Method::Post, "/batchModify", &json!({ "ids": ids })), "ids are more than 1000");
    let upload = "https://gmail.googleapis.com/upload/gmail/v1/users/me";
    for url in [format!("{upload}/messages/send?uploadType=whole"), format!("{upload}/messages/send")] {
        assert_eq!(against(Method::Post, &url, &json!({})).unwrap(), "it takes no such upload");
    }
}

#[test]
fn an_answer_holds_the_fields_asked_for_alone() {
    let given = |fields: &str| {
        let url = format!("{MESSAGES}/m1?fields={fields}");
        let asked = Asked::of(Method::Get, &url, None, b"").unwrap();
        let part =
            |name: &str| json!({ "filename": name, "body": { "size": 3 }, "headers": [{ "name": "A", "value": "b" }] });
        asked
            .given(Some(json!({ "id": "m1", "threadId": "t1", "payload": { "parts": [part("a"), part("b")] } })))
            .unwrap()
    };
    assert_eq!(given("id"), json!({ "id": "m1" }));
    assert_eq!(
        given("payload/parts/filename"),
        json!({ "payload": { "parts": [{ "filename": "a" }, { "filename": "b" }] } })
    );
    let sized = json!({ "headers": [{ "name": "A" }], "body": { "size": 3 } });
    assert_eq!(
        given("threadId,payload/parts(headers/name,body)"),
        json!({ "threadId": "t1", "payload": { "parts": [sized, sized] } })
    );
}

#[test]
fn an_answer_with_none_of_the_fields_asked_for_holds_nothing() {
    let given = |fields: &str| {
        let url = format!("https://gmail.googleapis.com/gmail/v1/users/me/history?startHistoryId=7&fields={fields}");
        Asked::of(Method::Get, &url, None, b"").unwrap().given(Some(json!({ "historyId": "7" })))
    };
    assert_eq!(given("nextPageToken,history(id)"), None);
    assert_eq!(given("historyId,nextPageToken,history(id)"), Some(json!({ "historyId": "7" })));
}

#[test]
fn ore_asks_the_person_to_let_it_do_all_it_does() {
    let allowed = client(&registered("")).scopes;
    for method in &API.methods {
        assert!(method.scopes.iter().any(|scope| allowed.contains(scope)), "{} isn't", method.id);
    }
}
