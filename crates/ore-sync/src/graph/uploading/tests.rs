use std::collections::VecDeque;
use std::sync::{Arc, LazyLock, Mutex};

use ore_net::{FetchError, Http, Method, Request, Response};

use super::*;
use crate::graph::testing::{Graph, UPLOADS, account_over, at, message};
use crate::quota::testing::Stopwatch;

/// Four pieces, the last a byte.
const SIZE: usize = 3 * PIECE + 1;

/// What befalls a request to an upload session.
enum Mishap {
    /// None: it goes, and is answered.
    None,
    /// It never got there.
    Lost,
    /// Outlook did as asked, and its answer was lost.
    Unheard,
    /// Outlook answers this in place of doing it.
    Answered(u16, &'static str),
    /// Outlook turns it away for too much at once, asking to be left alone for this many seconds.
    TurnedAway(u64),
}

/// A shaky way to `graph`: each request to an upload session meets the next of `mishaps`, and none
/// once they are through. Requests to Graph itself all get there.
struct Shaky {
    graph: Arc<Graph>,
    mishaps: Mutex<VecDeque<Mishap>>,
}

impl Http for Shaky {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        if !request.url.starts_with(UPLOADS) {
            return self.graph.send(request);
        }
        let broken = || Err(FetchError::Unanswered("reset".to_owned()));
        match self.mishaps.lock().unwrap().pop_front().unwrap_or(Mishap::None) {
            Mishap::None => self.graph.send(request),
            Mishap::Lost => broken(),
            Mishap::Unheard => self.graph.send(request).and_then(|_| broken()),
            Mishap::Answered(status, body) => {
                Ok(Response { status, content_type: None, retry_after: None, body: body.as_bytes().to_vec() })
            }
            Mishap::TurnedAway(seconds) => {
                let body = br#"{"error":{"code":"ApplicationThrottled","message":"Too much."}}"#.to_vec();
                let retry_after = Some(Duration::from_secs(seconds));
                Ok(Response { status: 429, content_type: None, retry_after, body })
            }
        }
    }
}

/// A file no two pieces of which are alike.
static FILE: LazyLock<Vec<u8>> = LazyLock::new(|| (0..SIZE).map(|n| (n % 253) as u8).collect());

/// How sending [`FILE`] to a new upload session ended, over a way that meets `mishaps`; whether the
/// message has it, whole; what the session was asked; and how long each wait was.
struct Sent {
    ended: Result<(), ServerError>,
    arrived: bool,
    /// The first byte of each piece handed over, and `None` for each question.
    asked: Vec<Option<usize>>,
    waits: Vec<u64>,
}

fn send(mishaps: impl Into<VecDeque<Mishap>>) -> Sent {
    let graph = Graph::new();
    let draft = graph.put(&message("me@outlook.com", "Draft", "d@x"), "f-drafts", at(0));
    let timer = Stopwatch::new();
    let shaky = Shaky { graph: graph.clone(), mishaps: Mutex::new(mishaps.into()) };
    let api = account_over(Arc::new(shaky), timer.clone()).api;
    let item = serde_json::json!({ "AttachmentItem": { "attachmentType": "file", "name": "a", "size": SIZE } });
    let opened = format!("/me/messages/{draft}/attachments/createUploadSession");
    let session = api.create(&opened, "application/json", item.to_string().into_bytes()).unwrap();
    let session: serde_json::Value = serde_json::from_slice(&session).unwrap();

    let ended = upload(&api, session["uploadUrl"].as_str().unwrap(), &FILE);

    let first = |request: &Request| {
        let range = request.headers.iter().find(|(name, _)| *name == "Content-Range")?;
        range.1.strip_prefix("bytes ")?.split('-').next()?.parse().ok()
    };
    let asked = graph.asked().iter().filter(|request| request.url.starts_with(UPLOADS)).map(first).collect();
    let arrived = graph.files_of(&draft).unwrap().iter().any(|arrived| arrived.data == *FILE);
    Sent { ended, arrived, asked, waits: timer.waits().iter().map(Duration::as_secs).collect() }
}

#[test]
fn a_file_goes_a_piece_at_a_time_with_nothing_asked_between() {
    let sent = send([]);
    assert_eq!((sent.ended, sent.arrived), (Ok(()), true));
    assert_eq!(sent.asked, [Some(0), Some(PIECE), Some(2 * PIECE), Some(3 * PIECE)]);
    assert!(sent.waits.is_empty());
}

#[test]
fn a_piece_that_never_got_there_goes_again_and_those_before_it_dont() {
    let sent = send([Mishap::None, Mishap::Lost]);
    assert_eq!((sent.ended, sent.arrived), (Ok(()), true));
    assert_eq!(sent.asked, [Some(0), None, Some(PIECE), Some(2 * PIECE), Some(3 * PIECE)]);
    assert_eq!(sent.waits, [1]);
}

#[test]
fn a_piece_that_got_there_unheard_doesnt_go_again() {
    let sent = send([Mishap::None, Mishap::Unheard]);
    assert_eq!((sent.ended, sent.arrived), (Ok(()), true));
    assert_eq!(sent.asked, [Some(0), Some(PIECE), None, Some(2 * PIECE), Some(3 * PIECE)]);
}

#[test]
fn a_session_that_fails_for_a_moment_or_loses_its_place_is_asked_where_to_go_on_from() {
    let where_it_stands = ["{\"nextExpectedRanges\":[\"3932160\"]}", "{\"NextExpectedRanges\":[\"3932160-12288000\"]}"];
    for (status, answered) in [408, 416, 500, 503, 504].into_iter().zip(where_it_stands.into_iter().cycle()) {
        let sent = send([Mishap::None, Mishap::Answered(status, ""), Mishap::Answered(200, answered)]);
        assert_eq!((sent.ended, sent.arrived), (Ok(()), true), "{status}");
        assert_eq!(sent.asked, [Some(0), Some(PIECE), Some(2 * PIECE), Some(3 * PIECE)], "{status}");
        assert_eq!(sent.waits, [1], "{status}");
    }
}

#[test]
fn a_session_that_takes_no_more_for_now_is_left_alone_for_as_long_as_it_says() {
    let sent = send([Mishap::None, Mishap::TurnedAway(40), Mishap::TurnedAway(50)]);
    assert_eq!((sent.ended, sent.arrived), (Ok(()), true));
    assert_eq!(sent.asked, [Some(0), None, Some(PIECE), Some(2 * PIECE), Some(3 * PIECE)]);
    assert_eq!(sent.waits.iter().sum::<u64>(), 40 + 50, "{:?}", sent.waits);

    let sent = send([Mishap::None, Mishap::TurnedAway(600)]);
    assert!(matches!(sent.ended, Err(ServerError::RateLimited(_))), "longer than anyone waits: {:?}", sent.ended);
    assert_eq!((sent.asked, sent.waits.iter().sum::<u64>()), (vec![Some(0)], 1), "and nothing is asked meanwhile");
}

#[test]
fn a_way_that_stays_broken_is_waited_on_longer_each_time_then_given_up() {
    let mishaps: Vec<Mishap> = std::iter::repeat_with(|| Mishap::Lost).take(20).collect();
    let sent = send(mishaps);
    assert!(matches!(&sent.ended, Err(ServerError::Unavailable(why)) if why.contains("reset")), "{:?}", sent.ended);
    assert!(!sent.arrived);
    assert_eq!(sent.waits, [1, 4, 16]);
}

#[test]
fn a_piece_that_gets_there_starts_the_waits_anew() {
    let sent = send([Mishap::Lost, Mishap::Lost, Mishap::None, Mishap::None, Mishap::Lost]);
    assert_eq!((sent.ended, sent.arrived), (Ok(()), true));
    assert_eq!(sent.waits, [1, 4, 1]);
}

#[test]
fn a_session_outlook_forgot_or_turned_down_isnt_asked_again() {
    let expired = send([Mishap::None, Mishap::Answered(404, "")]);
    assert!(
        matches!(expired.ended, Err(ServerError::Unavailable(_))),
        "another try may do better: {:?}",
        expired.ended
    );
    let refused = send([Mishap::Answered(400, r#"{"error":{"code":"Blocked","message":"Not that kind of file."}}"#)]);
    assert_eq!(refused.ended, Err(ServerError::Refused("Not that kind of file.".to_owned())));
    assert!(expired.waits.is_empty() && refused.waits.is_empty());
}

#[test]
fn a_file_whose_last_piece_went_unheard_isnt_taken_for_there() {
    let sent = send([Mishap::None, Mishap::None, Mishap::None, Mishap::Unheard]);
    // It is there, as it happens; but Outlook, whose session is over, only says it has no such session.
    assert!(sent.arrived);
    assert!(matches!(&sent.ended, Err(ServerError::Unavailable(why)) if why.contains("reset")), "{:?}", sent.ended);
}

#[test]
fn an_account_token_never_goes_to_a_session_nor_a_file_over_an_open_connection() {
    let graph = Graph::new();
    let api = account_over(graph.clone(), Stopwatch::new()).api;
    let sent = upload(&api, "http://uploads.outlook.test/sessions/u1", &FILE);
    assert!(matches!(sent, Err(ServerError::Garbled(_))), "{sent:?}");
    assert!(graph.asked().is_empty());

    upload(&api, &format!("{UPLOADS}u1"), &FILE).unwrap_err();
    let [asked] = graph.asked().try_into().unwrap();
    assert_eq!(asked.method, Method::Put);
    assert!(asked.headers.iter().all(|(name, _)| *name != "Authorization"));
}

/// The state and effect a try that put the piece from byte `from`, `tries` having failed before it,
/// comes to with `taken`.
fn stepped(mut state: State, taken: Taken) -> (State, Effect) {
    let effect = step(&mut state, taken, SIZE);
    (state, effect)
}

#[test]
fn an_answer_that_doesnt_say_how_far_it_came_is_taken_at_its_word() {
    let putting = |from| State::Putting { from, tries: 1 };
    let next = |from, to| (State::Putting { from, tries: 0 }, Effect::Put(from..to));
    // Only the last piece's answer ends it, whatever the others say.
    for taken in [Taken::UpTo(None), Taken::Whole] {
        assert_eq!(stepped(putting(0), taken.clone()), next(PIECE, 2 * PIECE));
        assert_eq!(stepped(putting(3 * PIECE), taken).1, Effect::Finish(Ok(())));
    }
    assert_eq!(stepped(putting(3 * PIECE), Taken::UpTo(Some(SIZE))).1, Effect::Finish(Ok(())));
    // Part of a piece kept, the rest of it goes next.
    assert_eq!(stepped(putting(0), Taken::UpTo(Some(9))), next(9, 9 + PIECE));
}

#[test]
fn a_session_that_goes_nowhere_or_back_comes_to_an_end() {
    let failed = ServerError::Unavailable("reset".to_owned());
    let asking = |tries| State::Asking { from: PIECE, tries, failed: failed.clone() };
    // The same piece asked for again counts as the try it was.
    let (state, effect) = stepped(asking(3), Taken::UpTo(Some(PIECE)));
    assert_eq!(effect, Effect::Put(PIECE..2 * PIECE));
    assert!(matches!(stepped(state, Taken::UpTo(Some(PIECE))).1, Effect::Finish(Err(_))), "tried often enough");
    for nowhere in [Some(0), Some(SIZE), Some(3 * PIECE), None] {
        let (_, effect) = stepped(asking(1), Taken::UpTo(nowhere));
        assert_eq!(effect, Effect::Finish(Err(failed.clone())), "{nowhere:?}");
    }
}
