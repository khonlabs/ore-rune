use jiff::Timestamp;

use super::*;
use crate::address::same_email;
use crate::{Action, MailIntent, fixture};

/// Days of which only the last has begun by `today`, the rest never: a count by the day that is
/// all today's.
fn only(today: Timestamp) -> Days {
    let mut days = [Timestamp::MAX; DAYS];
    days[DAYS - 1] = today;
    days
}

/// Days that never begin: nothing counts by them.
const NEVER: Days = [Timestamp::MAX; DAYS];

/// The demo's inboxes with every message read but `unread`.
fn glance_with(unread: &[MessageId]) -> (MailStore, Glance) {
    let mut store = fixture::demo();
    let all = store.messages_in(Scope::AllInboxes).into_owned();
    store.apply(&MailIntent::new(Action::MarkRead(true), all), Timestamp::UNIX_EPOCH).unwrap();
    store.apply(&MailIntent::new(Action::MarkRead(false), unread.iter().copied()), Timestamp::UNIX_EPOCH).unwrap();
    let glance = Glance::of(&store, Scope::AllInboxes, NEVER);
    (store, glance)
}

#[test]
fn it_counts_what_the_scope_lists_and_the_sidebar_counts() {
    let store = fixture::demo();
    for scope in [Scope::AllInboxes, Scope::Flagged, Scope::AllMail, Scope::Mailbox(fixture::PERSONAL_INBOX)] {
        let glance = Glance::of(&store, scope, NEVER);
        let listed = store.messages_in(scope);

        assert_eq!(glance.total, listed.len(), "{scope:?}");
        assert_eq!(glance.unread, store.unread_count(scope), "{scope:?}");
        let count = |is: fn(&crate::Message) -> bool| {
            listed.iter().filter_map(|&id| store.message(id)).filter(|message| is(message)).count()
        };
        assert_eq!(glance.flagged, count(crate::Message::is_flagged), "{scope:?}");
        assert_eq!(glance.with_files, count(crate::Message::has_files), "{scope:?}");
        assert_eq!(glance.this_week(), 0, "nothing came on days that never begin");
    }
}

#[test]
fn the_writers_stand_newest_first_as_the_list_does() {
    let store = fixture::demo();
    let glance = Glance::of(&store, Scope::AllInboxes, NEVER);
    let listed = store.messages_in(Scope::AllInboxes);
    let places: Vec<usize> =
        glance.writers.iter().filter_map(|writer| listed.iter().position(|&row| row == writer.newest)).collect();

    assert_eq!(places.len(), glance.writers.len(), "each is known by a message the scope lists");
    assert!(places.is_sorted());
}

#[test]
fn one_person_with_several_unread_messages_is_one_writer_known_by_their_newest() {
    let store = fixture::demo();
    let listed = store.messages_in(Scope::AllInboxes).into_owned();
    let from = |id: MessageId| store.message(id).map(|message| message.from.email.clone()).unwrap_or_default();
    // Two messages from one sender, and one from another.
    let (newer, older) = listed
        .iter()
        .enumerate()
        .find_map(|(at, &id)| {
            listed[at + 1..].iter().find(|&&other| same_email(&from(id), &from(other))).map(|&other| (id, other))
        })
        .expect("the demo has someone who wrote twice");
    let other = *listed.iter().find(|&&id| !same_email(&from(id), &from(newer))).expect("and someone else");

    let (_, glance) = glance_with(&[newer, older, other]);

    assert_eq!(glance.unread, 3);
    assert_eq!(glance.writers.len(), 2);
    let twice = glance.writers.iter().find(|writer| writer.newest == newer).expect("known by their newest");
    assert_eq!(twice.unread, 2);
    assert_eq!(glance.writers.iter().map(|writer| writer.unread).sum::<usize>(), glance.unread);
}

#[test]
fn mail_counts_as_todays_from_the_moment_the_day_began() {
    let store = fixture::demo();
    let listed = store.messages_in(Scope::AllInboxes);
    let newest = store.message(listed[0]).expect("the demo has mail").received;
    let since = |today| Glance::of(&store, Scope::AllInboxes, only(today)).today();

    assert_eq!(since(Timestamp::UNIX_EPOCH), listed.len());
    assert!(since(newest) >= 1, "what came as the day began is today's");
    assert_eq!(since(Timestamp::MAX), 0);
}

#[test]
fn with_everything_read_the_person_is_caught_up() {
    let (_, glance) = glance_with(&[]);

    assert!(glance.is_caught_up());
    assert!(glance.writers.is_empty());
    assert!(glance.total > 0, "read mail is still counted");
}

#[test]
fn each_message_counts_on_the_day_it_came_and_none_before_the_first() {
    let store = fixture::demo();
    let listed = store.messages_in(Scope::AllInboxes);
    let mut came: Vec<Timestamp> = listed.iter().filter_map(|&id| store.message(id)).map(|m| m.received).collect();
    came.sort_unstable();
    came.dedup();
    assert!(came.len() >= 3, "the demo's mail came at several times");
    let (second, last) = (came[1], came[came.len() - 1]);
    // A week whose first six days all begin as the second-oldest message came, and whose last
    // begins as the newest did.
    let mut days = [second; DAYS];
    days[DAYS - 1] = last;

    let glance = Glance::of(&store, Scope::AllInboxes, days);

    let on_or_after = |since: Timestamp| {
        listed.iter().filter_map(|&id| store.message(id)).filter(|message| message.received >= since).count()
    };
    assert_eq!(glance.today(), on_or_after(last));
    assert_eq!(glance.this_week(), on_or_after(second), "what came before the first day counts on none");
    assert_eq!(glance.by_day[DAYS - 2], on_or_after(second) - on_or_after(last), "on the last day begun by then");
    assert!(glance.by_day[..DAYS - 2].iter().all(|&count| count == 0));
}

#[test]
fn a_correspondence_counts_what_one_person_wrote_wherever_it_is_filed() {
    let store = fixture::demo();
    let kept = store.messages_in(Scope::AllMail);
    let theirs = |email: &str| -> Vec<&crate::Message> {
        kept.iter().filter_map(|&id| store.message(id)).filter(|message| message.from.is(email)).collect()
    };
    let email = &store.message(store.messages_in(Scope::AllInboxes)[0]).expect("the demo has mail").from.email;

    let held = Correspondence::with(&store, email);

    let wrote = theirs(email);
    assert!(held.messages >= 1);
    assert_eq!(held.messages, wrote.len());
    assert_eq!(held.unread, wrote.iter().filter(|message| !message.is_read()).count());
    assert_eq!(held.with_files, wrote.iter().filter(|message| message.has_files()).count());
    assert_eq!(held.since, wrote.iter().map(|message| message.received).min());
    assert_eq!(Correspondence::with(&store, &email.to_uppercase()), held, "an address reads the same in any case");
}

#[test]
fn someone_who_never_wrote_has_no_correspondence() {
    let store = fixture::demo();

    assert_eq!(Correspondence::with(&store, "nobody@nowhere.example"), Correspondence::default());
}

#[test]
fn mail_thrown_away_is_no_part_of_a_correspondence() {
    let mut store = fixture::demo();
    let newest = store.messages_in(Scope::AllInboxes)[0];
    let email = store.message(newest).expect("the demo has mail").from.email.clone();
    let before = Correspondence::with(&store, &email);

    store.apply(&MailIntent::new(Action::Trash, [newest]), Timestamp::UNIX_EPOCH).unwrap();

    assert_eq!(Correspondence::with(&store, &email).messages, before.messages - 1);
}
