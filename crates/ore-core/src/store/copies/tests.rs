use crate::store::sync::tests::{HOME, header, inbox, mailbox, named, store, upserts};
use crate::{Action, Address, Header, MailIntent, MailStore, MessageId, Scope, fixture};

/// Ploy's answer to her "Plans", sent to the person and to a list they are on, as server
/// `remote` calls it, which came `seconds` in.
fn answer(remote: &str, seconds: i64) -> Header {
    let mut answer = header(remote, &["INBOX"], seconds);
    answer.subject = "Re: Plans".to_owned();
    answer.message_id = Some("<plans-answer@example.com>".to_owned());
    answer.in_reply_to = Some("<plans@example.com>".to_owned());
    answer.references = vec!["<plans@example.com>".to_owned()];
    answer
}

/// The same answer as the list passed it on, its footer under it.
fn through_the_list(remote: &str, seconds: i64) -> Header {
    Header { list_id: Some("Team <team.lists.example>".to_owned()), ..answer(remote, seconds) }
}

/// Ploy's "Plans", and her answer twice in the Inbox: straight from her, then from the list, two
/// seconds on. Gives the store, "Plans", the copy straight from her and the list's.
fn answered_twice() -> (MailStore, MessageId, MessageId, MessageId) {
    let mut store = store();
    let mut plans = header("plans", &["INBOX"], 0);
    plans.subject = "Plans".to_owned();
    let headers = vec![plans, answer("direct", 10), through_the_list("listed", 12)];
    store.apply_changes(HOME, upserts(inbox(), headers)).unwrap();
    let id = |remote| named(&store, HOME, remote);
    let (plans, direct, listed) = (id("plans"), id("direct"), id("listed"));
    assert_eq!(store.conversation_at(plans), [plans, direct, listed], "one conversation, each copy in it");
    (store, plans, direct, listed)
}

fn inbox_listed(store: &MailStore) -> Vec<MessageId> {
    store.messages_in(Scope::Mailbox(mailbox(store, HOME, "INBOX"))).into_owned()
}

#[test]
fn a_message_that_came_twice_reads_once_by_the_copy_as_its_sender_wrote_it() {
    let (store, plans, direct, listed) = answered_twice();
    assert_eq!(store.conversation(plans), [plans, direct], "the list's copy, its footer under it, stays out");
    assert_eq!(store.conversation(direct), [plans, direct]);
    assert_eq!(store.conversation(listed), [plans, listed], "opened, the list's copy shows itself");
    assert_eq!(store.gathered(plans, fixture::DAY0).unwrap().count, 2, "two messages, however many copies");
    assert!(store.is_in_conversation(listed, direct), "the other copy is of the conversation still");
}

#[test]
fn its_row_shows_the_copy_as_its_sender_wrote_it_and_reading_it_reads_every_copy() {
    let (mut store, plans, direct, listed) = answered_twice();
    let listed_in_inbox = inbox_listed(&store);
    assert_eq!(listed_in_inbox[0], listed, "the list's copy came last");

    let rows = store.gather(&listed_in_inbox);
    assert_eq!(rows.rows(), [direct], "one row, by the copy as Ploy wrote it");
    assert_eq!(rows.stood_for(&store, [direct]), [plans, direct, listed], "archived, every copy leaves");

    let marked = rows.marked_together(&store, [direct]);
    store.apply(&MailIntent::new(Action::MarkRead(true), marked), fixture::DAY0).unwrap();
    assert!(!store.gathered(direct, fixture::DAY0).unwrap().unread, "the list's copy is read with the rest");
}

#[test]
fn by_message_a_message_that_came_twice_is_one_row_for_both_copies() {
    let (store, plans, direct, listed) = answered_twice();
    let rows = store.gather_by_message(&inbox_listed(&store));
    assert_eq!(rows.rows(), [direct, plans], "in place of its newest copy, by the copy as Ploy wrote it");
    assert_eq!(rows.stood_for(&store, [direct]), [direct, listed]);
    assert_eq!(rows.marked_together(&store, [listed]), [direct, listed], "a mark goes on both");
    assert_eq!(rows.stood_for(&store, [plans]), [plans]);
}

#[test]
fn another_sender_claiming_the_message_id_is_never_taken_for_a_copy() {
    let (mut store, plans, direct, _) = answered_twice();
    let claimed = Header { from: Address::new("Ploy", "ploy@elsewhere.example"), ..answer("claimed", 20) };
    store.apply_changes(HOME, upserts(inbox(), vec![claimed])).unwrap();
    let claimed = named(&store, HOME, "claimed");
    assert_eq!(store.conversation(plans), [plans, direct, claimed]);
    assert_eq!(store.gather_by_message(&inbox_listed(&store)).rows(), [claimed, direct, plans]);
}

#[test]
fn the_message_id_in_another_conversation_is_never_taken_for_a_copy() {
    let (mut store, plans, direct, _) = answered_twice();
    let elsewhere =
        Header { subject: "Lunch".to_owned(), in_reply_to: None, references: Vec::new(), ..answer("elsewhere", 20) };
    store.apply_changes(HOME, upserts(inbox(), vec![elsewhere])).unwrap();
    let elsewhere = named(&store, HOME, "elsewhere");
    assert_eq!(store.conversation(plans), [plans, direct]);
    assert_eq!(store.conversation(elsewhere), [elsewhere]);
    assert_eq!(store.gather_by_message(&inbox_listed(&store)).rows(), [elsewhere, direct, plans]);
}

/// The answer as a list passed it on under its own name, as Google Groups does for a sender whose
/// domain asks it to (DMARC), naming `author` in Reply-To.
fn under_the_lists_name(remote: &str, seconds: i64, author: &str) -> Header {
    Header {
        from: Address::new("'Ploy' via Team", "team@lists.example"),
        reply_to: vec![Address::new("Ploy", author)],
        ..through_the_list(remote, seconds)
    }
}

/// Ploy's "Plans" and her answer straight from her, then `more` in the Inbox. Gives the store,
/// "Plans" and the answer.
fn answered_then(more: Vec<Header>) -> (MailStore, MessageId, MessageId) {
    let mut store = store();
    let mut plans = header("plans", &["INBOX"], 0);
    plans.subject = "Plans".to_owned();
    let mut headers = vec![plans, answer("direct", 10)];
    headers.extend(more);
    store.apply_changes(HOME, upserts(inbox(), headers)).unwrap();
    let (plans, direct) = (named(&store, HOME, "plans"), named(&store, HOME, "direct"));
    (store, plans, direct)
}

#[test]
fn a_list_that_wrote_its_name_over_the_authors_still_passed_on_their_copy() {
    let (store, plans, direct) = answered_then(vec![under_the_lists_name("listed", 12, "ploy@example.com")]);
    let listed = named(&store, HOME, "listed");
    assert_eq!(store.conversation(plans), [plans, direct], "the copy Ploy wrote, under her own name");
    assert_eq!(store.gathered(plans, fixture::DAY0).unwrap().count, 2);
    assert_eq!(store.gather(&inbox_listed(&store)).stood_for(&store, [direct]), [plans, direct, listed]);
}

#[test]
fn a_list_copy_naming_another_author_stays_apart() {
    let (store, plans, direct) = answered_then(vec![under_the_lists_name("listed", 12, "nok@example.com")]);
    let listed = named(&store, HOME, "listed");
    assert_eq!(store.conversation(plans), [plans, direct, listed]);
}

#[test]
fn a_copy_that_only_says_it_came_through_a_list_never_hides_the_authors_own() {
    let claimed = Header { from: Address::new("Ploy", "ploy@elsewhere.example"), ..answer("claimed", 20) };
    let bridge = Header {
        from: Address::email("ploy@elsewhere.example"),
        reply_to: vec![Address::email("ploy@example.com")],
        ..through_the_list("bridge", 15)
    };
    let (store, plans, direct) = answered_then(vec![bridge, claimed]);
    let claimed = named(&store, HOME, "claimed");
    assert_eq!(store.conversation(plans), [plans, direct, claimed], "Ploy's own answer still shows");
}
