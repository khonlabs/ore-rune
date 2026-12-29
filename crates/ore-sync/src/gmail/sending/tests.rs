use std::sync::Arc;

use ore_core::{Address, OutgoingMessage, Stamp, Timestamp};
use ore_mime::builder::{self, Purpose};
use ore_net::FetchError;

use super::*;
use crate::Transport;
use crate::gmail::testing::{self, Break, Gmail, message, note};
use crate::google::batch;
use crate::transport::testing::{prepared, send_in_steps, send_ready};

/// The Message-ID of the message in the Inbox, which [`reply`] answers.
const ANSWERED: &str = "noon@example.com";

/// A day, in seconds.
const DAY: i64 = 86_400;

fn date(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_428_800 + second).unwrap()
}

/// Gmail, with a message in its Inbox: its id there.
fn gmail_with_a_message() -> (Arc<Gmail>, String) {
    let gmail = Gmail::new();
    let id = gmail.put(&message("Ploy <ploy@example.com>", "Noon?", ANSWERED), &["INBOX"], date(-600));
    (gmail, id)
}

/// The account's answer to the message in the Inbox, saying `text`.
fn reply(text: &str) -> Built {
    let reply = OutgoingMessage {
        from: Address::new("Me", "me@gmail.com"),
        to: vec![Address::new("Ploy", "ploy@example.com")],
        subject: "Re: Noon?".to_owned(),
        text: text.to_owned(),
        in_reply_to: Some(ANSWERED.to_owned()),
        references: vec![ANSWERED.to_owned()],
        ..OutgoingMessage::default()
    };
    builder::build(&reply, Purpose::Transmission, Stamp { date: date(0), unique: 7 })
}

fn transport(gmail: &Arc<Gmail>) -> impl Transport + use<> {
    testing::account(gmail).transport()
}

/// The messages in Sent.
fn sent(gmail: &Gmail) -> Vec<String> {
    gmail.ids().into_iter().filter(|id| gmail.labels_of(id).unwrap() == ["SENT"]).collect()
}

/// `message` as it is looked for.
fn sought(message: &Built) -> Sought {
    Sought { message_id: message.message_id.clone(), since: date(0), sent: None, goes_in_doubt: false }
}

/// Whether nothing went, only for now, leaving what was there before.
fn put_off(unfinished: &Unfinished) -> bool {
    matches!(unfinished, Unfinished { why: SendError::TurnedBack(ServerError::Unavailable(_)), left: None })
}

#[test]
fn mail_sent_names_its_bcc_recipients_and_gmail_keeps_it_in_sent() {
    let gmail = Gmail::new();
    let message = note("me@gmail.com");
    let name = prepared(&mut transport(&gmail), &message).unwrap();
    assert_eq!(gmail.ids(), [""; 0], "ready, nothing goes yet");

    let receipt = send_ready(&mut transport(&gmail), &name, &message).unwrap();
    let [kept] = &gmail.ids()[..] else { panic!("one message: {:?}", gmail.ids()) };
    assert_eq!(receipt.kept_as, Some(RemoteRef::new(kept.as_str())), "by the name Gmail calls its copy");
    assert_eq!(gmail.labels_of(kept).unwrap(), ["SENT"]);
    let source = String::from_utf8(gmail.source_of(kept).unwrap()).unwrap();
    assert!(source.starts_with("Bcc: Anan <anan@example.org>\r\n"), "{source}");
}

#[test]
fn a_reply_joins_the_conversation_it_answers_or_starts_one_where_that_is_gone() {
    let (gmail, original) = gmail_with_a_message();
    send_in_steps(&mut transport(&gmail), &reply("Yes.")).unwrap();
    assert_eq!(gmail.thread_of(&sent(&gmail)[0]), gmail.thread_of(&original));

    // Deleted elsewhere once Ore found it, as Gmail opens the place for the reply or takes it there.
    let (gmail, original) = gmail_with_a_message();
    let mut transport = transport(&gmail);
    let reply = reply("Yes.");
    let name = prepared(&mut transport, &reply).unwrap();
    gmail.delete_before_upload(&original);
    let turned_down = send_ready(&mut transport, &name, &reply).unwrap_err();
    let Unfinished { why: SendError::TurnedBack(ServerError::Unavailable(_)), left: Some(left) } = turned_down else {
        panic!("it is made ready anew: {turned_down:?}")
    };
    let Ok(Prepared::Ready(name)) = transport.prepare(&reply, &left, &sought(&reply)) else {
        panic!("without the conversation")
    };
    send_ready(&mut transport, &name, &reply).unwrap();
    assert_eq!(sent(&gmail).len(), 1);
}

#[test]
fn a_message_gmail_wont_have_whatever_conversation_it_joins_says_why() {
    let (gmail, _) = gmail_with_a_message();
    let mut transport = transport(&gmail);
    let reply = reply("Yes.");
    let mut left = Left::Nothing;
    for may_be_its_conversation in [true, false] {
        let Ok(Prepared::Ready(name)) = transport.prepare(&reply, &left, &sought(&reply)) else {
            panic!("ready to go")
        };
        gmail.break_uploads([Break::Spared, Break::With(400)]);
        let unfinished = send_ready(&mut transport, &name, &reply).unwrap_err();
        gmail.heal();
        let why = matches!(&unfinished.why, SendError::TurnedBack(ServerError::Refused(why)) if why == "Backend Error");
        assert_eq!(why, !may_be_its_conversation, "{unfinished:?}");
        left = unfinished.left.unwrap_or(Left::Nothing);
    }
    assert_eq!(sent(&gmail), [""; 0]);
}

#[test]
fn a_message_that_never_got_to_gmail_didnt_go() {
    let gmail = Gmail::new();
    let mut transport = transport(&gmail);
    let message = note("me@gmail.com");
    let name = prepared(&mut transport, &message).unwrap();
    let failures = [
        Box::new(|gmail: &Gmail| gmail.cut_off(FetchError::Unanswered("reset".to_owned()))) as Box<dyn Fn(&Gmail)>,
        Box::new(|gmail: &Gmail| gmail.cut_off(FetchError::Unreachable("offline".to_owned()))),
        Box::new(|gmail: &Gmail| gmail.fail_with(503, r#"{"error":{"message":"Backend Error"}}"#)),
    ];
    for fails in failures {
        fails(&gmail);
        assert!(put_off(&transport.prepare(&message, &Left::Nothing, &sought(&message)).unwrap_err()));
        assert!(put_off(&send_ready(&mut transport, &name, &message).unwrap_err()));
        gmail.heal();
    }
    gmail.fail_with(400, r#"{"error":{"code":400,"message":"Invalid To header"}}"#);
    let refused = ServerError::Refused("Invalid To header".to_owned());
    assert_eq!(prepared(&mut transport, &message), Err(SendError::TurnedBack(refused).into()));
    gmail.heal();
    send_ready(&mut transport, &name, &message).unwrap();
    assert_eq!(sent(&gmail).len(), 1);
}

#[test]
fn a_message_goes_once_however_often_it_is_sent_by_its_name() {
    let gmail = Gmail::new();
    let mut transport = transport(&gmail);
    let message = note("me@gmail.com");
    let name = prepared(&mut transport, &message).unwrap();
    gmail.break_uploads([Break::Spared, Break::After(usize::MAX), Break::With(503)]);
    let first = send_ready(&mut transport, &name, &message).unwrap();
    assert_eq!(send_ready(&mut transport, &name, &message), Ok(first.clone()));
    assert_eq!(transport.settle(&name, &sought(&message)), Ok(Settled::Went(first)));
    assert_eq!(sent(&gmail).len(), 1);
}

#[test]
fn a_message_gmail_took_in_an_answer_that_cant_be_read_is_asked_after() {
    let gmail = Gmail::new();
    let mut transport = transport(&gmail);
    let message = note("me@gmail.com");
    let name = prepared(&mut transport, &message).unwrap();
    gmail.break_uploads([Break::Spared, Break::DoneWith(200)]);
    let receipt = send_ready(&mut transport, &name, &message).unwrap();
    assert_eq!(receipt.kept_as, Some(RemoteRef::new(sent(&gmail)[0].as_str())));

    // Something on the way that answers in Gmail's place never says that a message went.
    let name = prepared(&mut transport, &message).unwrap();
    gmail.break_uploads([Break::Spared]);
    gmail.break_uploads(std::iter::repeat_n(Break::With(200), 10));
    let unfinished = send_ready(&mut transport, &name, &message).unwrap_err();
    gmail.heal();
    assert!(matches!(unfinished.why, SendError::Uncertain(_)), "{unfinished:?}");
    assert_eq!(transport.settle(&name, &sought(&reply("Another."))), Ok(Settled::Unsent));
    assert_eq!(sent(&gmail).len(), 1);
}

#[test]
fn a_message_that_reads_otherwise_than_gmail_was_to_take_it_never_joins_what_it_has() {
    let (gmail, _) = gmail_with_a_message();
    let mut transport = transport(&gmail);
    let before = reply("Yes.");
    let name = prepared(&mut transport, &before).unwrap();
    gmail.break_uploads([Break::Spared, Break::After(100)]);
    gmail.break_uploads(std::iter::repeat_n(Break::Unreachable, 5));
    assert!(put_off(&send_ready(&mut transport, &name, &before).unwrap_err()) || !gmail.asked().is_empty());
    gmail.heal();

    // Ore was updated since, say, and writes it out another way.
    let after = reply("Yes!");
    assert_eq!(after.message_id, before.message_id);
    let asked = gmail.asked().len();
    let spoiled = send_ready(&mut transport, &name, &after).unwrap_err();
    assert_eq!(spoiled.left, Some(Left::Spoiled(name)));
    assert_eq!(gmail.asked().len(), asked, "nothing of it went there");
    let Ok(Prepared::Ready(name)) = transport.prepare(&after, &spoiled.left.unwrap(), &sought(&after)) else {
        panic!("made anew")
    };
    send_ready(&mut transport, &name, &after).unwrap();
    let [sent] = &sent(&gmail)[..] else { panic!("one message") };
    assert!(String::from_utf8(gmail.source_of(sent).unwrap()).unwrap().contains("Yes!"));
}

#[test]
fn a_place_gmail_let_go_of_or_ore_cant_read_is_replaced() {
    let gmail = Gmail::new();
    let mut transport = transport(&gmail);
    let message = note("me@gmail.com");
    let name = prepared(&mut transport, &message).unwrap();
    gmail.forget_uploads();
    for name in [name, RemoteRef::new("an earlier Ore's")] {
        let spoiled = send_ready(&mut transport, &name, &message).unwrap_err();
        assert!(matches!(spoiled.why, SendError::TurnedBack(ServerError::Unavailable(_))), "{spoiled:?}");
        assert_eq!(spoiled.left, Some(Left::Spoiled(name.clone())));
        assert!(matches!(transport.prepare(&message, &Left::Spoiled(name), &sought(&message)), Ok(Prepared::Ready(_))));
    }
    assert_eq!(sent(&gmail), [""; 0]);
}

#[test]
fn a_message_that_went_isnt_made_ready_again_whatever_is_left_of_it() {
    let gmail = Gmail::new();
    let mut transport = transport(&gmail);
    let message = note("me@gmail.com");
    let name = prepared(&mut transport, &message).unwrap();
    send_ready(&mut transport, &name, &message).unwrap();
    let kept = RemoteRef::new(sent(&gmail)[0].as_str());
    for forgotten in [false, true] {
        if forgotten {
            gmail.forget_uploads();
        }
        for left in [Left::Spoiled(name.clone()), Left::Ready(name.clone()), Left::Unnamed] {
            let Ok(Prepared::Went(receipt)) = transport.prepare(&message, &left, &sought(&message)) else {
                panic!("it went: {left:?}")
            };
            assert_eq!(receipt.kept_as, Some(kept.clone()));
        }
        let Ok(Settled::Went(receipt)) = transport.settle(&name, &sought(&message)) else { panic!("it went") };
        assert_eq!(receipt.kept_as, Some(kept.clone()));
    }

    gmail.cut_off(FetchError::Unreachable("offline".to_owned()));
    assert!(put_off(&transport.prepare(&message, &Left::Unnamed, &sought(&message)).unwrap_err()));
}

#[test]
fn a_message_gmail_cant_say_went_goes_again_only_where_the_person_has_it_go_in_doubt() {
    let gmail = Gmail::new();
    let mut transport = transport(&gmail);
    let message = note("me@gmail.com");
    let name = prepared(&mut transport, &message).unwrap();
    let in_doubt = Sought { goes_in_doubt: true, ..sought(&message) };

    // Gmail can't describe one of the messages in Sent. The place says that it isn't this one, while it is there.
    let other = gmail.put(&testing::message("Me <me@gmail.com>", "Other", "other@x"), &["SENT"], date(-60));
    gmail.fail_on(&other);
    assert_eq!(transport.settle(&name, &sought(&message)), Ok(Settled::Unsent));
    let left = Left::Spoiled(name.clone());
    assert!(matches!(transport.prepare(&message, &left, &sought(&message)), Ok(Prepared::Ready(_))));
    gmail.forget_uploads();
    for left in [left, Left::Unnamed] {
        let untold = Ok(Prepared::Untold("Backend Error.".to_owned()));
        assert_eq!(transport.prepare(&message, &left, &sought(&message)), untold);
        assert!(matches!(transport.prepare(&message, &left, &in_doubt), Ok(Prepared::Ready(_))));
    }
    gmail.heal();

    // Gmail has it whole, and never says that it sent it.
    let name = prepared(&mut transport, &message).unwrap();
    gmail.break_uploads(std::iter::once(Break::Spared).chain(std::iter::repeat_n(Break::Stalled, 20)));
    assert!(matches!(send_ready(&mut transport, &name, &message).unwrap_err().why, SendError::Uncertain(_)));
    let left = Left::Spoiled(name);
    let untold = Ok(Prepared::Untold("Gmail is still sending it.".to_owned()));
    assert_eq!(transport.prepare(&message, &left, &sought(&message)), untold);
    assert!(matches!(transport.prepare(&message, &left, &in_doubt), Ok(Prepared::Ready(_))));
    gmail.heal();
}

#[test]
fn a_place_that_turned_the_message_down_for_the_accounts_sake_doesnt_hold_it_back_after() {
    let (gmail, original) = gmail_with_a_message();
    let mut transport = transport(&gmail);
    let reply = reply("Yes.");
    let name = prepared(&mut transport, &reply).unwrap();
    gmail.break_uploads([Break::Spared, Break::ForGood(429, "User-rate limit exceeded (Mail sending)")]);

    let turned_down = send_ready(&mut transport, &name, &reply).unwrap_err();
    assert!(matches!(turned_down.why, SendError::TurnedBack(ServerError::RateLimited(_))), "{turned_down:?}");
    let left = turned_down.left.expect("another place is needed");
    let Ok(Prepared::Ready(name)) = transport.prepare(&reply, &left, &sought(&reply)) else { panic!("ready to go") };
    send_ready(&mut transport, &name, &reply).unwrap();
    assert_eq!(gmail.thread_of(&sent(&gmail)[0]), gmail.thread_of(&original), "in its conversation still");
}

#[test]
fn what_became_of_a_message_is_told_at_its_place() {
    let gmail = Gmail::new();
    let mut transport = transport(&gmail);
    let message = note("me@gmail.com");
    let name = prepared(&mut transport, &message).unwrap();
    let mut settled = || transport.settle(&name, &sought(&message));
    assert_eq!(settled(), Ok(Settled::Unsent), "none of it is there");

    gmail.break_uploads([Break::Spared, Break::After(100)]);
    gmail.break_uploads(std::iter::repeat_n(Break::Unreachable, 5));
    send_ready(&mut testing::account(&gmail).transport(), &name, &message).unwrap_err();
    assert_eq!(settled(), Ok(Settled::Unsent), "some of it is");

    gmail.cut_off(FetchError::Unreachable("offline".to_owned()));
    assert!(matches!(settled(), Err(ServerError::Unavailable(_))));
    gmail.heal();
    gmail.forget_uploads();
    assert_eq!(settled(), Ok(Settled::Nothing));
}

#[test]
fn a_message_is_found_among_all_that_went_since_it_was_sent() {
    let gmail = Gmail::new();
    let mut transport = transport(&gmail);
    let message = note("me@gmail.com");
    let put = |n: usize, second: i64| {
        gmail.put(&testing::message("Me <me@gmail.com>", "Other", &format!("{n}@x")), &["SENT"], date(second))
    };
    put(0, -4 * DAY);
    let copy = gmail.put(&message.bytes(), &["SENT"], date(-60));
    (1..120).for_each(|n| drop(put(n, i64::try_from(n).unwrap())));
    let asked = gmail.asked().len();
    let found = transport.find_sent(&sought(&message)).unwrap().unwrap();
    let went = Receipt { message_id: message.message_id.clone(), kept_as: Some(RemoteRef::new(copy.as_str())) };
    assert_eq!(found, went);
    let batches = gmail.asked()[asked..].iter().filter(|request| request.url.contains("/batch/")).count();
    assert_eq!(batches, AT_ONCE.div_ceil(batch::MOST), "it went soon after it was sent: those are read first");

    assert_eq!(transport.find_sent(&Sought { message_id: "none@x".to_owned(), ..sought(&message) }), Ok(None));
    let later = Sought { since: date(3 * DAY), ..sought(&message) };
    assert_eq!(transport.find_sent(&later), Ok(None), "one that went long before is another");
}
