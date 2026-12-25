use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ore_core::ServerError;
use ore_net::FetchError;
use serde_json::Value;

use super::{Api, Got, Outcome, Page, ROOT, literal, query, read, url};
use crate::SendError;
use crate::graph::batch::Item;
use crate::graph::testing::{Failure, Graph, account_over, at, message};
use crate::quota::testing::Stopwatch;

/// The way to `graph`, and what counts its waits.
fn way_to(graph: &Arc<Graph>) -> (Api, Arc<Stopwatch>) {
    let stopwatch = Stopwatch::new();
    (account_over(graph.clone(), stopwatch.clone()).api, stopwatch)
}

/// `count` messages in the Inbox: their ids.
fn mail(graph: &Graph, count: i64) -> Vec<String> {
    (0..count).map(|n| graph.put(&message("a@example.com", "Hi", &format!("{n}@x")), "f-inbox", at(n))).collect()
}

/// A request for each of the messages `ids`.
fn gets(ids: &[String]) -> Vec<Item> {
    ids.iter().map(|id| Item::get(format!("/me/messages/{id}"))).collect()
}

/// The id each of `outcomes` found.
fn found(outcomes: &[Outcome]) -> Vec<Option<String>> {
    let id = |body: &Vec<u8>| serde_json::from_slice::<Value>(body).unwrap()["id"].as_str().unwrap().to_owned();
    outcomes.iter().map(|outcome| outcome.as_ref().ok().and_then(|found| found.as_ref().map(id))).collect()
}

fn all(ids: &[String]) -> Vec<Option<String>> {
    ids.iter().cloned().map(Some).collect()
}

const fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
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
fn every_request_asks_for_ids_that_outlive_moves() {
    let graph = Graph::new();
    let (api, _) = way_to(&graph);

    api.get::<Value>("/me/mailFolders/inbox").unwrap();
    api.batch(&[Item::get("/me/mailFolders/drafts".to_owned())]).unwrap();

    for request in graph.asked() {
        let prefer = request.headers.iter().find(|(name, _)| *name == "Prefer").map(|(_, value)| value.as_str());
        assert_eq!(prefer, Some("IdType=\"ImmutableId\""), "{}", request.url);
    }
    let batch: Value = serde_json::from_slice(&graph.asked()[1].body).unwrap();
    assert_eq!(batch["requests"][0]["headers"]["Prefer"], "IdType=\"ImmutableId\"");
}

/// What a search finds has no such ids, and Graph has refused a search that asked for them.
#[test]
fn a_search_alone_asks_for_no_ids_that_outlive_moves() {
    let graph = Graph::new();
    let ids = mail(&graph, 1);
    let (api, _) = way_to(&graph);

    let Got::Found(page) = api.find::<Page<Value>>("/me/messages?$search=%22Hi%22").unwrap() else { panic!() };

    let name = page.value[0]["id"].as_str().unwrap();
    assert_ne!(name, ids[0]);
    assert_eq!(api.lasting(&[name]).unwrap()[name], ids[0]);
    assert!(graph.asked().iter().all(|request| request.headers.iter().all(|(name, _)| *name != "Prefer")));
    assert_eq!(api.lasting(&[]), Ok(HashMap::new()), "nothing is asked of nothing");
}

/// Graph starts to answer before it has all it was asked for: what it fails at then cuts its answer off,
/// which says that all is well.
#[test]
fn a_list_that_breaks_off_partway_is_asked_for_again() {
    let graph = Graph::new();
    let ids = mail(&graph, 2);
    let (api, waits) = way_to(&graph);
    graph.fail(Failure::midway().at("/me/messages").times(1));
    let listed: Option<Page<Value>> = api.get("/me/messages").unwrap();
    assert_eq!(listed.unwrap().value.len(), ids.len());
    assert_eq!(waits.waits(), [secs(1)]);

    graph.fail(Failure::midway().at("/me/messages"));
    let listed = api.get::<Page<Value>>("/me/messages");
    assert!(matches!(listed, Err(ServerError::Garbled(_))), "{listed:?}");
}

/// Exchange cuts a preview after so many units of UTF-16, an emoji there in half.
#[test]
fn half_an_emoji_keeps_no_message_from_being_read() {
    let said = |text: &str| read::<Value>(format!(r#"{{"bodyPreview":"{text}"}}"#).as_bytes()).unwrap();
    let preview = |text: &str| said(text)["bodyPreview"].as_str().unwrap().to_owned();
    assert_eq!(preview(r"Sale \ud83c\udf89 now \ud83c"), "Sale 🎉 now \u{fffd}");
    assert_eq!(preview(r"\udf89 \ud83c\ud83c\udf89"), "\u{fffd} \u{fffd}🎉");
    assert_eq!(preview(r"C:\\ud83c \ud83c"), "C:\\ud83c \u{fffd}", "a backslash escaped starts nothing");
    let broken = read::<Value>(br#"{"value":[{"subject":"\ud83c"}{"error":{}}"#);
    assert!(matches!(broken, Err(ServerError::Garbled(_))));
}

#[test]
fn a_link_graph_lost_its_place_at_is_told_from_a_folder_gone() {
    let graph = Graph::new();
    let (api, _) = way_to(&graph);
    let read = |at: &str| api.read::<Value>(at, None);
    assert_eq!(read("/me/mailFolders/f-gone/messages"), Ok(Got::Missing));
    assert_eq!(read(&format!("{ROOT}/me/mailFolders/f-gone/messages?$skip=10")), Ok(Got::Expired));
    graph.fail(Failure::refusing(410, "syncStateNotFound"));
    assert_eq!(read(&format!("{ROOT}/me/mailFolders/f-inbox/messages/delta?$deltatoken=1")), Ok(Got::Expired));
}

#[test]
fn a_token_graph_turns_down_is_traded_once_for_a_new_one() {
    let graph = Graph::new();
    let (api, _) = way_to(&graph);
    graph.fail(Failure::refusing(401, "InvalidAuthenticationToken"));

    let read = api.get::<Value>("/me/mailFolders/inbox");

    assert!(matches!(read, Err(ServerError::SignInRefused(_))), "{read:?}");
    let asked = graph.asked();
    assert_eq!(asked.len(), 2);
    let bearer =
        |index: usize| asked[index].headers.iter().find(|(name, _)| *name == "Authorization").unwrap().1.clone();
    assert_eq!((bearer(0).as_str(), bearer(1).as_str()), ("Bearer token-1", "Bearer token-2"));
}

#[test]
fn a_token_that_runs_out_as_a_batch_runs_is_traded_for_what_it_left() {
    let graph = Graph::new();
    let (api, _) = way_to(&graph);
    let ids = mail(&graph, 5);
    graph.fail(Failure::refusing(401, "InvalidAuthenticationToken").at("/me/messages/").times(2));

    assert_eq!(found(&api.batch(&gets(&ids)).unwrap()), all(&ids));
    assert_eq!(graph.asked_for().len(), 5 + 2, "those turned down alone are asked again");

    graph.fail(Failure::refusing(401, "InvalidAuthenticationToken").at("/me/messages/"));
    let turned_out = api.batch(&gets(&ids));
    assert!(matches!(turned_out, Err(ServerError::SignInRefused(_))), "{turned_out:?}");
}

#[test]
fn a_batch_answers_each_request_in_the_order_asked_twenty_at_a_time() {
    let graph = Graph::new();
    let (api, _) = way_to(&graph);
    let ids = mail(&graph, 45);
    let outcomes = api.batch(&gets(&ids)).unwrap();
    assert_eq!(graph.asked().len(), 3);
    assert_eq!(found(&outcomes), all(&ids));
}

#[test]
fn what_outlook_turns_away_of_a_batch_goes_again_once_it_says() {
    let graph = Graph::new();
    let (api, stopwatch) = way_to(&graph);
    let ids = mail(&graph, 20);
    graph.run_at_once(4);

    assert_eq!(found(&api.batch(&gets(&ids)).unwrap()), all(&ids));

    assert_eq!(graph.asked().len(), 5, "four more are done each time");
    assert_eq!(stopwatch.waits(), [secs(1); 4], "as long as Outlook asks each time");
}

#[test]
fn an_account_outlook_wont_hear_of_for_a_while_waits() {
    let graph = Graph::new();
    let (api, stopwatch) = way_to(&graph);
    let ids = mail(&graph, 3);
    graph.fail(Failure::refusing(429, "ApplicationThrottled").at("/me/messages/"));
    let turned_away = api.batch(&gets(&ids));
    assert!(matches!(turned_away, Err(ServerError::RateLimited(_))), "{turned_away:?}");
    assert_eq!(graph.asked().len(), 6);
    assert_eq!(stopwatch.waits(), [1, 2, 4, 8, 16].map(secs));

    graph.heal();
    api.get::<Value>("/me/mailFolders/inbox").unwrap();
    graph.fail(Failure::refusing(429, "TooManyRequests").retry_after(3).times(1));
    api.get::<Value>("/me/mailFolders/inbox").unwrap();
    assert_eq!(stopwatch.waits().last(), Some(&secs(3)), "a request alone goes again too");

    graph.fail(Failure::refusing(429, "TooManyRequests").retry_after(600));
    let asked = graph.asked().len();
    for _ in 0..2 {
        assert!(matches!(api.get::<Value>("/me/mailFolders/inbox"), Err(ServerError::RateLimited(_))));
    }
    assert_eq!(graph.asked().len(), asked + 1, "and nothing is asked while it is to be left alone for long");
}

#[test]
fn one_message_outlook_fails_at_fails_alone() {
    let graph = Graph::new();
    let (api, stopwatch) = way_to(&graph);
    let ids = mail(&graph, 25);
    graph.fail(Failure::refusing(500, "InternalServerError").at(&ids[3]));
    graph.fail(Failure::refusing(412, "ErrorIrresolvableConflict").at(&ids[7]).times(2));

    let outcomes = api.batch(&gets(&ids)).unwrap();

    assert!(matches!(outcomes[3], Err(ServerError::Garbled(_))), "{:?}", outcomes[3]);
    let rest = |all: Vec<Option<String>>| all.into_iter().enumerate().filter(|(n, _)| *n != 3).map(|(_, id)| id);
    assert!(rest(found(&outcomes)).eq(rest(all(&ids))), "a change in the way of one passes, and the rest are read");
    assert_eq!(stopwatch.waits(), WAITED, "a moment between tries");
    let asked = |id: &str| graph.asked_for().iter().filter(|asked| asked.ends_with(&format!("/{id}"))).count();
    assert_eq!((asked(&ids[3]), asked(&ids[7]), asked(&ids[0])), (3, 3, 1));

    let alone = api.get::<Value>(&format!("/me/messages/{}", ids[3]));
    assert!(matches!(alone, Err(ServerError::Garbled(_))), "{alone:?}");
}

/// The waits between three tries.
const WAITED: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(3)];

#[test]
fn outlook_failing_at_everything_stops_the_account_for_now() {
    let graph = Graph::new();
    let (api, _) = way_to(&graph);
    let ids = mail(&graph, 2);
    graph.fail(Failure::refusing(503, "ServiceUnavailable").at("/me/"));
    assert!(matches!(api.batch(&gets(&ids)), Err(ServerError::Unavailable(_))));
    graph.heal();
    graph.fail(Failure::refusing(503, "ServiceUnavailable"));
    assert!(matches!(api.get::<Value>("/me/messages/m1"), Err(ServerError::Unavailable(_))));
}

#[test]
fn a_message_denied_is_no_account_denied() {
    let graph = Graph::new();
    let (api, _) = way_to(&graph);
    let ids = mail(&graph, 3);
    graph.fail(Failure::refusing(403, "ErrorAccessDenied").at(&ids[1]));
    let outcomes = api.batch(&gets(&ids)).unwrap();
    assert_eq!(outcomes[1], Err(ServerError::Refused("detail".to_owned())));
    assert!(outcomes[0].is_ok() && outcomes[2].is_ok());
    let alone = api.bytes(&format!("/me/messages/{}/$value", ids[1]), 1000);
    assert_eq!(alone, Err(ServerError::Refused("detail".to_owned())), "a download too");

    graph.fail(Failure::refusing(403, "ErrorAccessDenied").at("/me/"));
    for denied in [api.batch(&gets(&ids)).map(drop), api.get::<Value>("/me/messages").map(drop)] {
        assert!(matches!(&denied, Err(ServerError::SignInRefused(why)) if why.contains("allow it")), "{denied:?}");
    }
}

#[test]
fn an_account_whose_mailbox_is_away_for_now_is_refused_nothing() {
    let graph = Graph::new();
    let (api, _) = way_to(&graph);
    let ids = mail(&graph, 2);
    graph.fail(Failure::refusing(404, "MailboxNotEnabledForRESTAPI").at("/me/"));
    for asked in [api.batch(&gets(&ids)).map(drop), api.get::<Value>("/me/messages").map(drop)] {
        assert!(matches!(&asked, Err(ServerError::Unavailable(why)) if why.contains("no mailbox")), "{asked:?}");
    }
}

#[test]
fn a_page_in_outlooks_place_says_nothing_of_what_was_asked() {
    let graph = Graph::new();
    let (api, _) = way_to(&graph);
    let ids = mail(&graph, 2);
    for status in [200, 403, 404] {
        graph.fail(Failure::page(status));
        assert!(matches!(api.batch(&gets(&ids)), Err(ServerError::Unavailable(_))), "{status}");
        assert!(matches!(api.get::<Value>("/me/messages/m1"), Err(ServerError::Unavailable(_))), "{status}");
        let made = api.create("/me/mailFolders/drafts/messages", "text/plain", b"AAAA".to_vec());
        assert!(matches!(made, Err(SendError::TurnedBack(ServerError::Unavailable(_)))), "{status}: {made:?}");
    }
}

/// Taken for a list with nothing in it, it would say that a message never went.
#[test]
fn what_isnt_a_list_is_no_empty_one() {
    assert!(matches!(read::<Page<Value>>(br#"{"value":[]}"#), Ok(page) if page.value.is_empty()));
    assert!(matches!(read::<Page<Value>>(b"{}"), Err(ServerError::Garbled(_))));
}

#[test]
fn what_was_answered_before_a_batch_was_cut_off_is_told() {
    let graph = Graph::new();
    let (api, _) = way_to(&graph);
    let ids = mail(&graph, 30);
    let mut told = Vec::new();
    let stopped = api.each(&gets(&ids), |index, _| {
        told.push(index);
        graph.fail(Failure::cut_off(FetchError::Unreachable("offline".to_owned())));
    });
    assert!(matches!(stopped, Err(ServerError::Unavailable(_))), "{stopped:?}");
    assert_eq!(told, (0..20).collect::<Vec<_>>());
}

#[test]
fn a_request_that_makes_something_says_when_it_may_have_made_it() {
    let graph = Graph::new();
    let (api, _) = way_to(&graph);
    let make = || {
        let made = api.create("/me/mailFolders/drafts/messages", "text/plain", b"AAAA".to_vec());
        graph.heal();
        made
    };
    graph.fail(Failure::cut_off(FetchError::Unanswered("reset".to_owned())));
    assert!(matches!(make(), Err(SendError::Uncertain(_))));
    for status in [500, 503, 504] {
        graph.fail(Failure::refusing(status, "ServiceUnavailable"));
        assert!(matches!(make(), Err(SendError::Uncertain(_))), "{status}");
    }
    graph.fail(Failure::cut_off(FetchError::Unreachable("offline".to_owned())));
    assert!(matches!(make(), Err(SendError::TurnedBack(ServerError::Unavailable(_)))));
    graph.fail(Failure::refusing(400, "ErrorInvalidRequest"));
    assert_eq!(make(), Err(SendError::TurnedBack(ServerError::Refused("detail".to_owned()))));
    graph.fail(Failure::refusing(507, "InsufficientStorage"));
    assert!(matches!(make(), Err(SendError::TurnedBack(ServerError::Refused(why))) if why.contains("full")));
    graph.fail(Failure::refusing(412, "ErrorIrresolvableConflict"));
    assert!(matches!(make(), Err(SendError::TurnedBack(ServerError::Unavailable(_)))), "not done, and may yet be");

    graph.fail(Failure::refusing(429, "ApplicationThrottled").retry_after(1).times(2));
    assert!(make().is_ok(), "turned away before anything was done, it goes again");
}

#[test]
fn only_outlooks_own_word_says_that_it_took_a_message_on() {
    let graph = Graph::new();
    let (api, _) = way_to(&graph);
    let draft = graph.put(&message("me@outlook.com", "Hi", "d@x"), "f-drafts", at(0));
    graph.set_draft(&draft);
    for status in [200, 201, 204] {
        graph.fail(Failure::refusing(status, "").times(1));
        let taken_on = api.entrust(&format!("/me/messages/{draft}/send"));
        assert!(matches!(taken_on, Err(SendError::Uncertain(_))), "{status}: {taken_on:?}");
    }
    assert_eq!(api.entrust(&format!("/me/messages/{draft}/send")), Ok(true));
    assert_eq!(api.entrust("/me/messages/nowhere/send"), Ok(false));
}
