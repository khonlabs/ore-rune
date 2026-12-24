use jiff::SignedDuration;

use super::*;
use crate::fixture::{self, DAY0, WORK, WORK_INBOX};
use crate::{Address, Attachment, NewMessage};

/// The demo's conversation about the Reader's design: Ploy's draft, Nok's answer, and Ploy's
/// second round, unread.
fn reader_conversation(store: &MailStore) -> Vec<MessageId> {
    let first = store.messages_in(crate::Scope::Mailbox(fixture::DESIGN))[0];
    store.conversation(first)
}

fn zone(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap()
}

/// `minutes` after [`DAY0`].
fn at(minutes: i64) -> Timestamp {
    DAY0 + SignedDuration::from_mins(minutes)
}

/// A message from `from` in the Reader conversation, `minutes` after [`DAY0`].
fn add(store: &mut MailStore, from: (&str, &str), minutes: i64) -> MessageId {
    let message = NewMessage {
        account: WORK,
        mailboxes: vec![WORK_INBOX],
        from: Address::new(from.0, from.1).into(),
        subject: "Re: ร่างดีไซน์หน้า Reader รอบสอง".to_owned(),
        received: at(minutes),
        message_id: Some(format!("extra-{minutes}@ore.example").into()),
        thread_hint: Some("gm-reader".into()),
        size: None,
        ..NewMessage::default()
    };
    store.ingest(message).unwrap()
}

const PLOY: (&str, &str) = ("Ploy Srisuk", "ploy@ore.example");

/// The rows as `(day, message, side, leads)` for each bubble, a day as its date.
fn shape(rows: &[Row]) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            Row::Day(day) => day.to_string(),
            Row::Bubble(bubble) => format!(
                "{}{}{}",
                bubble.message.0,
                match bubble.side {
                    Side::Incoming => " in",
                    Side::Outgoing => " out",
                },
                if bubble.leads { " leads" } else { "" }
            ),
        })
        .collect()
}

#[test]
fn views_are_kept_by_their_names() {
    for view in ConversationView::ALL {
        assert_eq!(ConversationView::named(view.name()), Some(view));
    }
    assert_eq!(ConversationView::named("bubbles"), None);
    assert_eq!(ConversationView::default(), ConversationView::Thread, "what Ore always showed");
    assert_eq!(ChatOrder::default(), ChatOrder::NewestFirst);
    assert_eq!(ChatOrder::newest_first(false), ChatOrder::OldestFirst);
}

#[test]
fn the_persons_own_messages_are_outgoing_from_any_of_their_accounts() {
    let store = fixture::demo();
    let conversation = reader_conversation(&store);
    let sides: Vec<Side> = conversation.iter().map(|&id| Side::of(&store, store.message(id).unwrap())).collect();
    assert_eq!(sides, [Side::Incoming, Side::Outgoing, Side::Incoming]);

    // Written from the personal account into a work conversation: still the person's.
    let mut personal = store.message(conversation[1]).unwrap().clone();
    personal.from = Address::new("Nok", "NOK@example.com").into();
    assert_eq!(Side::of(&store, &personal), Side::Outgoing);
    personal.from = Address::new("Nok", "nok@elsewhere.example").into();
    assert_eq!(Side::of(&store, &personal), Side::Incoming);
}

#[test]
fn bubbles_fall_under_the_day_they_were_sent_where_the_person_is() {
    let store = fixture::demo();
    let conversation = reader_conversation(&store);
    let [first, answer, second] = conversation[..] else { panic!("three messages") };
    let (first, answer, second) = (first.0, answer.0, second.0);

    // In Bangkok the second round came the next morning.
    let rows = super::rows(&store, &conversation, &zone("Asia/Bangkok"), ChatOrder::OldestFirst);
    assert_eq!(
        shape(&rows),
        [
            "2026-12-04".to_owned(),
            format!("{first} in leads"),
            format!("{answer} out leads"),
            "2026-12-05".to_owned(),
            format!("{second} in leads"),
        ]
    );
    // In New York it came the same evening.
    let rows = super::rows(&store, &conversation, &zone("America/New_York"), ChatOrder::OldestFirst);
    assert_eq!(
        shape(&rows),
        [
            "2026-12-04".to_owned(),
            format!("{first} in leads"),
            format!("{answer} out leads"),
            format!("{second} in leads"),
        ]
    );
}

#[test]
fn days_follow_the_calendar_across_a_change_of_the_clocks() {
    let mut store = fixture::demo();
    let new_york = zone("America/New_York");
    // 8 March 2026: New York springs forward at 02:00, so 05:30 UTC is 00:30 EST and 06:30 UTC is
    // 03:30 EDT, the same day; 04:30 UTC was 23:30 the day before.
    let march = |hour: i64, minute: i64| {
        let day = "2026-03-08T00:00:00Z".parse::<Timestamp>().unwrap();
        (day + SignedDuration::from_hours(hour) + SignedDuration::from_mins(minute)).duration_since(DAY0).as_mins()
    };
    let ids = [march(4, 30), march(5, 30), march(6, 30)].map(|minutes| add(&mut store, PLOY, minutes));
    let rows = super::rows(&store, &ids, &new_york, ChatOrder::OldestFirst);
    let days: Vec<String> =
        rows.iter().filter_map(|row| if let Row::Day(day) = row { Some(day.to_string()) } else { None }).collect();
    assert_eq!(days, ["2026-03-07", "2026-03-08"]);
}

#[test]
fn a_senders_run_carries_their_name_once() {
    let mut store = fixture::demo();
    let a = add(&mut store, PLOY, 600);
    let b = add(&mut store, PLOY, 605);
    let c = add(&mut store, PLOY, 620);
    let d = add(&mut store, ("Nok Chaiyo", "nok@ore.example"), 621);
    let e = add(&mut store, ("Nok Chaiyo", "nok@ore.example"), 622);
    let rows = super::rows(&store, &[a, b, c, d, e], &zone("Asia/Bangkok"), ChatOrder::OldestFirst);
    let leads: Vec<(MessageId, bool)> = rows
        .iter()
        .filter_map(|row| if let Row::Bubble(bubble) = row { Some((bubble.message, bubble.leads)) } else { None })
        .collect();
    assert_eq!(leads, [(a, true), (b, false), (c, true), (d, true), (e, false)], "c came over ten minutes on");
}

#[test]
fn newest_first_flips_the_whole_chat_and_keeps_moments_alike_in_order() {
    let mut store = fixture::demo();
    let conversation = reader_conversation(&store);
    let same = [add(&mut store, PLOY, 900), add(&mut store, PLOY, 900)];
    let all: Vec<MessageId> = conversation.iter().copied().chain(same).collect();
    let bangkok = zone("Asia/Bangkok");
    let oldest = super::rows(&store, &all, &bangkok, ChatOrder::OldestFirst);
    let newest = super::rows(&store, &all, &bangkok, ChatOrder::NewestFirst);
    let messages = |rows: &[Row]| rows.iter().filter_map(|row| row.message()).collect::<Vec<_>>();
    let mut flipped = messages(&oldest);
    flipped.reverse();
    assert_eq!(messages(&newest), flipped);
    assert_eq!(messages(&oldest), all, "oldest first, the same moment by id");
    assert!(matches!(newest[0], Row::Day(day) if day.to_string() == "2026-12-05"), "today on top");
    // Again, the same.
    assert_eq!(super::rows(&store, &all, &bangkok, ChatOrder::NewestFirst), newest);
}

#[test]
fn a_single_message_an_empty_one_and_one_of_files_alone_are_bubbles() {
    let mut store = fixture::demo();
    let file = Attachment { part: "2".into(), name: "plan.pdf".into(), size: 1, ..Attachment::default() };
    let message = NewMessage {
        account: WORK,
        mailboxes: vec![WORK_INBOX],
        from: Address::new("Mika", "mika@ore.example").into(),
        received: DAY0,
        attachments: vec![file].into(),
        ..NewMessage::default()
    };
    let id = store.ingest(message).unwrap();
    let rows = super::rows(&store, &store.conversation(id), &zone("Asia/Bangkok"), ChatOrder::NewestFirst);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1], Row::Bubble(Bubble { message: id, side: Side::Incoming, leads: true }));

    let transcript = super::transcript(&store, &[id], |_| "now".to_owned(), |_| String::new());
    assert_eq!(transcript, "# (No subject)\n\n**Mika** · now\n\n*Attached: plan.pdf*\n");
}

#[test]
fn a_transcript_reads_oldest_first_each_message_under_who_sent_it_and_when() {
    let store = fixture::demo();
    let mut conversation = reader_conversation(&store);
    conversation.reverse();
    let transcript = super::transcript(
        &store,
        &conversation,
        |when| when.to_string(),
        |message| if message.from.email == "nok@ore.example" { "Lovely.".to_owned() } else { "Round two.".to_owned() },
    );
    assert_eq!(
        transcript,
        "# ร่างดีไซน์หน้า Reader รอบสอง\n\n\
         **Ploy Srisuk** · 2026-12-04T09:20:00Z\n\nRound two.\n\n*Attached: reader-round-2.png*\n\n---\n\n\
         **Nok Chaiyo** · 2026-12-04T11:00:00Z\n\nLovely.\n\n---\n\n\
         **Ploy Srisuk** · 2026-12-05T02:41:00Z\n\nRound two.\n\n*Attached: reader-states.png*\n"
    );
    assert_eq!(super::transcript(&store, &[], |_| String::new(), |_| String::new()), "");
}
