use crate::{Action, MailIntent, Scope, Timestamp, fixture};

use super::*;

/// The demo's Inbox, and a conversation in it of more than one message, by its newest listed.
fn inbox_with_a_conversation() -> (MailStore, Vec<MessageId>, MessageId) {
    let store = fixture::demo();
    let listed = store.messages_in(Scope::AllMail);
    let row = *listed.iter().find(|id| store.conversation_at(**id).len() > 1).expect("a conversation of several");
    (store, listed, row)
}

#[test]
fn a_conversation_lists_once_by_its_newest_message_in_place() {
    let (store, listed, row) = inbox_with_a_conversation();
    let rows = store.gather(&listed).rows().to_vec();
    assert!(rows.contains(&row));
    let thread = store.message(row).unwrap().thread;
    assert_eq!(rows.iter().filter(|id| store.message(**id).unwrap().thread == thread).count(), 1);
    let first = listed.iter().position(|id| store.message(*id).unwrap().thread == thread).unwrap();
    assert_eq!(listed[first], row, "the newest of it stands for it");
    let kept: Vec<_> = listed.iter().filter(|id| rows.contains(id)).copied().collect();
    assert_eq!(kept, rows, "in the list's order");
}

#[test]
fn a_row_stands_for_its_conversation_where_it_lies_and_gathers_it() {
    let (mut store, _, row) = inbox_with_a_conversation();
    let members = store.conversation_at(row);
    assert!(members.contains(&row) && members.len() > 1);
    let gathered = store.gathered(row, fixture::DAY0).unwrap();
    assert_eq!(gathered.count, members.len());
    assert!(!gathered.senders.is_empty());

    // One of it thrown away no longer counts with the rest, and stands alone in Trash.
    let other = *members.iter().find(|id| **id != row).unwrap();
    store.apply(&MailIntent::one(Action::Trash, other), Timestamp::from_second(1).unwrap()).unwrap();
    assert!(!store.conversation_at(row).contains(&other));
    assert_eq!(store.conversation_at(other), [other], "Trash's row reaches only what is in Trash");
}

#[test]
fn the_person_is_me_among_those_who_wrote() {
    let store = fixture::demo();
    let listed = store.messages_in(Scope::AllMail);
    let mine = listed.iter().find(|id| {
        let from = &store.message(**id).unwrap().from.email;
        store.accounts().iter().any(|account| account.can_send_from(from))
    });
    let row = *mine.expect("a message the person sent");
    assert!(store.gathered(row, fixture::DAY0).unwrap().senders.iter().any(|name| name == ME));
}

/// The message of `store` whose Message-ID is `id`.
fn by_message_id(store: &MailStore, id: &str) -> MessageId {
    let all = store.messages_in(Scope::AllMail);
    *all.iter().find(|m| store.message(**m).unwrap().message_id.as_deref() == Some(id)).expect(id)
}

#[test]
fn a_row_acts_on_what_the_list_shows_of_its_conversation_and_leaves_the_persons_replies_in_sent() {
    let store = fixture::demo();
    let reply = by_message_id(&store, "reader-r2-re1@ore.example");
    let newest = by_message_id(&store, "reader-r2-re2@ore.example");
    let first = by_message_id(&store, "reader-r2@ore.example");

    let inbox = store.gather(&store.messages_in(Scope::Mailbox(fixture::WORK_INBOX)));
    let row = *inbox.iter().find(|id| [newest, first].contains(id)).unwrap();
    assert_eq!(row, newest, "its newest in the Inbox stands for it");
    let stood = inbox.stood_for(&store, [row]);
    assert!(stood.contains(&newest) && !stood.contains(&reply), "the reply in Sent is not the Inbox's");
    assert_eq!(inbox.stood_for(&store, [reply]), stood, "opened from it, a message of it stands for the row");

    let everything = store.gather(&store.messages_in(Scope::AllMail));
    assert!(everything.stood_for(&store, [newest]).contains(&reply), "All Mail shows the reply too");
    assert!(store.conversation_at(row).contains(&reply), "the row still shows the whole conversation");

    let by_message = store.gather_by_message(&store.messages_in(Scope::Mailbox(fixture::WORK_INBOX)));
    assert_eq!(by_message.stood_for(&store, [row, row]), [row], "a message alone, once");
}

#[test]
fn unread_mail_counts_once_a_conversation_as_gmail_counts_it_by_conversation() {
    let mut store = fixture::demo();
    let inbox = Scope::Mailbox(fixture::WORK_INBOX);
    let listed = store.messages_in(inbox);
    store.apply(&MailIntent::new(Action::MarkRead(false), listed.iter().copied()), fixture::DAY0).unwrap();
    let rows = store.gather(&listed).rows().len();
    assert!(rows < listed.len(), "a conversation holds more than one of them");
    assert_eq!(store.unread_count(inbox), listed.len());
    assert_eq!(store.unread_conversations(inbox), rows);
    let everywhere = store.messages_in(Scope::AllInboxes);
    let gathering = store.gather(&everywhere);
    let unread_rows = gathering
        .rows()
        .iter()
        .filter(|row| gathering.stood_for(&store, [**row]).iter().any(|id| !store.message(*id).unwrap().is_read()))
        .count();
    assert_eq!(store.unread_conversations(Scope::AllInboxes), unread_rows, "each inbox's apart");

    store.apply(&MailIntent::new(Action::MarkRead(true), listed.iter().copied()), fixture::DAY0).unwrap();
    assert_eq!((store.unread_count(inbox), store.unread_conversations(inbox)), (0, 0));
}

#[test]
fn conversations_a_message_joins_together_count_as_one() {
    use crate::store::sync::tests::{HOME, header, inbox, mailbox, store, upserts};
    let mut store = store();
    let about = |remote: &str, references: &[&str]| {
        let mut header = header(remote, &["INBOX"], 10);
        header.subject = "Plans".to_owned();
        header.references = references.iter().map(|r| format!("<{r}@example.com>")).collect();
        header
    };
    store.apply_changes(HOME, upserts(inbox(), vec![about("a", &[]), about("b", &[])])).unwrap();
    let inbox_scope = Scope::Mailbox(mailbox(&store, HOME, "INBOX"));
    assert_eq!(store.unread_conversations(inbox_scope), 2, "two conversations apart");

    store.apply_changes(HOME, upserts(inbox(), vec![about("c", &["a", "b"])])).unwrap();
    assert_eq!(store.unread_conversations(inbox_scope), 1, "one conversation now");
    assert_eq!(store.unread_count(inbox_scope), 3);
}

#[test]
fn marking_a_conversation_read_marks_it_whole_where_its_row_lies_and_a_message_alone_by_message() {
    let store = fixture::demo();
    let listed = store.messages_in(Scope::Mailbox(fixture::DESIGN));
    let gathering = store.gather(&listed);
    let row = *gathering
        .rows()
        .iter()
        .find(|row| store.conversation_at(**row).iter().any(|id| !listed.contains(id)))
        .expect("a conversation in Design with mail outside it");
    let whole = store.conversation_at(row);
    assert_eq!(gathering.marked_together(&store, [row]), whole, "its row reads for all of it");
    assert_eq!(
        gathering.whole_rows(&store, whole.iter().copied()),
        std::slice::from_ref(&whole),
        "all of it chosen is one row still"
    );
    assert!(gathering.stood_for(&store, [row]).len() < whole.len(), "filing stays with what the list shows");
    assert_eq!(store.gather_by_message(&listed).marked_together(&store, [row]), [row]);
}

/// A notification names a message the list may not show, or show only what was thrown away of its
/// conversation: it goes with the kept rest of it all the same.
#[test]
fn a_kept_message_goes_with_the_kept_rest_of_its_conversation_whatever_the_list_shows() {
    let (mut store, _, row) = inbox_with_a_conversation();
    let members = store.conversation_at(row);
    let thrown = members[0];
    store.apply(&MailIntent::one(Action::Trash, thrown), Timestamp::from_second(1).unwrap()).unwrap();
    let kept = store.conversation_at(row);
    let trash = store.gather(&[thrown]);
    assert_eq!(trash.marked_together(&store, [row]), kept, "from Trash, open in the window");
    assert_eq!(trash.marked_together(&store, [thrown]), [thrown], "Trash's own row stays in Trash");
    let listed = store.gather(&kept);
    assert_eq!(listed.marked_together(&store, [thrown]), kept, "a row chosen by a message thrown away since");
}
