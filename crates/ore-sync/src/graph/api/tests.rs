use ore_core::ServerError;
use ore_net::{FetchError, Response};
use serde_json::Value;

use super::{Got, ROOT, found, got, literal, query, url};
use crate::SendError;
use crate::graph::batch::{Answer, Item};
use crate::graph::testing::{Graph, account, at, message};

fn refusal(code: &str) -> Vec<u8> {
    format!(r#"{{"error":{{"code":"{code}","message":"detail"}}}}"#).into_bytes()
}

fn alone(status: u16, code: &str) -> Result<Got<Vec<u8>>, ServerError> {
    got(Response { status, content_type: None, body: refusal(code) })
}

fn in_batch(status: u16, code: &str) -> Result<Option<Vec<u8>>, ServerError> {
    found(Answer { status, body: refusal(code) })
}

#[test]
fn what_graph_keeps_nothing_of_or_forgot_the_round_of_says_so() {
    assert_eq!(got(Response { status: 200, content_type: None, body: b"{}".to_vec() }), Ok(Got::Found(b"{}".to_vec())));
    assert_eq!(alone(404, "ErrorItemNotFound"), Ok(Got::Missing));
    assert_eq!(alone(410, "Gone"), Ok(Got::Expired));
    assert_eq!(alone(400, "SyncStateNotFound"), Ok(Got::Expired));
    assert_eq!(alone(400, "syncStateInvalid"), Ok(Got::Expired));
    assert_eq!(alone(400, "resyncRequired"), Ok(Got::Expired));
    assert_eq!(in_batch(404, "ErrorItemNotFound"), Ok(None));
    assert_eq!(found(Answer { status: 201, body: b"{}".to_vec() }), Ok(Some(b"{}".to_vec())));
}

#[test]
fn graphs_refusals_mean_for_the_account_what_they_say() {
    assert!(matches!(alone(401, "InvalidAuthenticationToken"), Err(ServerError::SignInRefused(_))));
    assert!(matches!(alone(403, "ErrorAccessDenied"), Err(ServerError::SignInRefused(_))));
    assert_eq!(alone(403, "ErrorSendAsDenied"), Err(ServerError::Refused("detail".to_owned())));
    assert!(matches!(alone(429, "ApplicationThrottled"), Err(ServerError::RateLimited(_))));
    assert_eq!(alone(503, "ServiceUnavailable"), Err(ServerError::Unavailable("detail".to_owned())));
    assert_eq!(alone(400, "ErrorInvalidRequest"), Err(ServerError::Refused("detail".to_owned())));
    assert!(matches!(alone(413, "RequestEntityTooLarge"), Err(ServerError::Refused(why)) if why.contains("larger")));
}

#[test]
fn a_request_of_a_batch_turned_down_is_about_what_it_asked() {
    // The batch itself got past the account's sign-in.
    assert_eq!(in_batch(403, "ErrorAccessDenied"), Err(ServerError::Refused("detail".to_owned())));
    assert_eq!(in_batch(400, "ErrorInvalidIdMalformed"), Err(ServerError::Refused("detail".to_owned())));
}

#[test]
fn an_account_graph_keeps_no_mailbox_of_is_no_missing_message() {
    for missing in [alone(404, "MailboxNotEnabledForRESTAPI").map(|_| None), in_batch(404, "MailboxNotFound")] {
        assert!(
            matches!(&missing, Err(ServerError::Refused(why)) if why.contains("no Outlook mailbox")),
            "{missing:?}"
        );
    }
}

#[test]
fn requests_go_to_graph_alone() {
    assert_eq!(url("/me/messages"), Ok(format!("{ROOT}/me/messages")));
    let link = format!("{ROOT}/me/mailFolders/f/messages/delta?$deltatoken=1");
    assert_eq!(url(&link), Ok(link.clone()));
    for elsewhere in ["https://graph.example.com/v1.0/me", "https://graph.microsoft.com/v1.0evil/me", "me/messages"] {
        assert!(matches!(url(elsewhere), Err(ServerError::Garbled(_))), "{elsewhere}");
    }
}

#[test]
fn queries_and_literals_are_written_as_graph_reads_them() {
    assert_eq!(query(&[]), "");
    assert_eq!(
        query(&[("$search", "\"from:ploy AND a+b\""), ("$top", "10")]),
        "?$search=%22from%3Aploy%20AND%20a%2Bb%22&$top=10"
    );
    assert_eq!(literal("O'Brien"), "'O''Brien'");
}

#[test]
fn a_token_graph_turns_down_is_traded_once_for_a_new_one() {
    let graph = Graph::new();
    let api = account(&graph).api;
    graph.fail_with(401, r#"{"error":{"code":"InvalidAuthenticationToken","message":"expired"}}"#);

    let read = api.get::<Value>("/me/mailFolders/inbox");

    assert!(matches!(read, Err(ServerError::SignInRefused(_))), "{read:?}");
    let asked = graph.asked();
    assert_eq!(asked.len(), 2);
    let bearer =
        |index: usize| asked[index].headers.iter().find(|(name, _)| *name == "Authorization").unwrap().1.clone();
    assert_eq!((bearer(0).as_str(), bearer(1).as_str()), ("Bearer token-1", "Bearer token-2"));
}

#[test]
fn every_request_asks_for_ids_that_outlive_moves() {
    let graph = Graph::new();
    let api = account(&graph).api;

    api.get::<Value>("/me/mailFolders/inbox").unwrap();
    api.batch(&[Item::get("/me/mailFolders/drafts".to_owned())]).unwrap();

    for request in graph.asked() {
        let prefer = request.headers.iter().find(|(name, _)| *name == "Prefer").map(|(_, value)| value.as_str());
        assert_eq!(prefer, Some("IdType=\"ImmutableId\""), "{}", request.url);
    }
    let batch: Value = serde_json::from_slice(&graph.asked()[1].body).unwrap();
    assert_eq!(batch["requests"][0]["headers"]["Prefer"], "IdType=\"ImmutableId\"");
}

#[test]
fn a_batch_answers_each_request_in_the_order_asked_twenty_at_a_time() {
    let graph = Graph::new();
    let api = account(&graph).api;
    let ids: Vec<String> =
        (0..45).map(|n| graph.put(&message("a@example.com", "Hi", &format!("{n}@x")), "f-inbox", at(n))).collect();
    let items: Vec<Item> = ids.iter().map(|id| Item::get(format!("/me/messages/{id}"))).collect();

    let answers = api.batch(&items).unwrap();

    assert_eq!(graph.asked().len(), 3);
    let answered: Vec<String> = answers
        .iter()
        .map(|answer| serde_json::from_slice::<Value>(&answer.body).unwrap()["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(answered, ids);
}

#[test]
fn requests_turned_away_for_the_moment_are_asked_again_while_each_batch_gets_one_done() {
    let graph = Graph::new();
    let api = account(&graph).api;
    let ids: Vec<String> =
        (0..5).map(|n| graph.put(&message("a@example.com", "Hi", &format!("{n}@x")), "f-inbox", at(n))).collect();
    let items: Vec<Item> = ids.iter().map(|id| Item::get(format!("/me/messages/{id}"))).collect();
    graph.busy(3);

    let answers = api.batch(&items).unwrap();

    assert!(answers.iter().all(|answer| answer.status == 200));
    assert_eq!(graph.asked().len(), 2);

    graph.busy(5);
    let turned_away = api.batch(&items);
    assert!(matches!(turned_away, Err(ServerError::RateLimited(_))), "{turned_away:?}");
}

#[test]
fn a_request_that_makes_something_says_when_it_may_have_made_it() {
    let graph = Graph::new();
    let api = account(&graph).api;
    let make = || api.create("/me/sendMail", "text/plain", b"AAAA".to_vec());

    graph.cut_off(FetchError::Unanswered("reset".to_owned()));
    assert!(matches!(make(), Err(SendError::Uncertain(_))));
    graph.fail_with(500, &String::from_utf8(refusal("InternalServerError")).unwrap());
    assert!(matches!(make(), Err(SendError::Uncertain(_))));
    graph.fail_with(503, &String::from_utf8(refusal("ServiceUnavailable")).unwrap());
    assert!(matches!(make(), Err(SendError::TurnedBack(ServerError::Unavailable(_)))));
    graph.cut_off(FetchError::Unreachable("offline".to_owned()));
    assert!(matches!(make(), Err(SendError::TurnedBack(ServerError::Unavailable(_)))));
    graph.fail_with(400, &String::from_utf8(refusal("ErrorInvalidRequest")).unwrap());
    assert_eq!(make(), Err(SendError::TurnedBack(ServerError::Refused("detail".to_owned()))));
}

#[test]
fn a_file_goes_to_its_upload_session_safely_and_without_the_accounts_token() {
    let graph = Graph::new();
    let api = account(&graph).api;

    let elsewhere = api.upload("http://uploads.outlook.test/sessions/u1", "bytes 0-0/1".to_owned(), vec![0]);
    assert!(matches!(elsewhere, Err(ServerError::Garbled(_))), "{elsewhere:?}");
    // A session Outlook forgot: the message goes again later.
    let forgotten = api.upload("https://uploads.outlook.test/sessions/u9", "bytes 0-0/1".to_owned(), vec![0]);
    assert!(matches!(forgotten, Err(ServerError::Unavailable(_))), "{forgotten:?}");
    let asked = graph.asked();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].headers.iter().all(|(name, _)| *name != "Authorization"));
}
