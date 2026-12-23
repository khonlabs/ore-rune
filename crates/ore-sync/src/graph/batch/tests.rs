use std::time::Duration;

use ore_core::ServerError;
use serde_json::{Value, json};

use super::{Item, read, write};

#[test]
fn each_request_is_named_by_where_it_is_and_one_that_could_send_something_always_does() {
    let items = [
        Item::get("/me/messages/m1".to_owned()),
        Item::patch("/me/messages/m1".to_owned(), json!({ "isRead": true })),
        Item::post_empty("/me/messages/m1/permanentDelete".to_owned()),
    ];

    let written: Value = serde_json::from_slice(&write(&items.iter().collect::<Vec<_>>())).unwrap();

    let requests = written["requests"].as_array().unwrap();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0]["id"], "0");
    assert_eq!(requests[0]["method"], "GET");
    assert_eq!(requests[0]["url"], "/me/messages/m1");
    assert!(requests[0].get("body").is_none());
    assert!(requests[0]["headers"].get("Content-Type").is_none());
    assert_eq!(requests[1]["method"], "PATCH");
    assert_eq!(requests[1]["body"], json!({ "isRead": true }));
    assert_eq!(requests[2]["body"], json!({}));
    assert_eq!(requests[2]["headers"]["Content-Type"], "application/json");
}

#[test]
fn answers_come_back_in_the_order_asked_whatever_order_graph_gave_them() {
    let body = json!({ "responses": [
        { "id": "1", "status": 429, "headers": { "retry-after": "9" },
          "body": { "error": { "code": "ApplicationThrottled" } } },
        { "id": "0", "status": 204 },
    ]});

    let answers = read(body.to_string().as_bytes(), 2).unwrap();

    assert_eq!((answers[0].status, answers[0].retry_after, answers[0].body.len()), (204, None, 0));
    assert_eq!((answers[1].status, answers[1].retry_after), (429, Some(Duration::from_secs(9))));
    assert_eq!(serde_json::from_slice::<Value>(&answers[1].body).unwrap()["error"]["code"], "ApplicationThrottled");
}

#[test]
fn a_batch_missing_an_answer_or_naming_one_it_wasnt_asked_is_garbled() {
    let one = json!({ "responses": [{ "id": "0", "status": 200, "body": {} }] }).to_string();
    let stranger = json!({ "responses": [{ "id": "7", "status": 200 }] }).to_string();
    for (body, count) in [(one.as_str(), 2), (stranger.as_str(), 1), ("not json", 1)] {
        assert!(matches!(read(body.as_bytes(), count), Err(ServerError::Garbled(_))), "{body}");
    }
}
