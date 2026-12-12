use crate::fixture::{self, DESIGN, PERSONAL_INBOX, WORK_IMPORTANT};
use crate::{Action, MailIntent, MailStore, Scope, StoreError};

fn first(store: &MailStore, scope: Scope) -> crate::MessageId {
    store.messages_in(scope)[0]
}

/// The Design conversation's first message, which Gmail marked important.
fn design(store: &MailStore) -> crate::MessageId {
    let marked = |id: &&crate::MessageId| {
        store.message(**id).is_some_and(|m| m.message_id.as_deref() == Some("reader-r2@ore.example"))
    };
    *store.messages_in(Scope::Mailbox(DESIGN)).iter().find(marked).unwrap()
}

#[test]
fn mail_wearing_its_accounts_important_label_is_important_and_folders_mark_none() {
    let store = fixture::demo();
    let design = design(&store);
    assert_eq!(store.importance(store.message(design).unwrap()), Some(true));
    let personal = first(&store, Scope::Mailbox(PERSONAL_INBOX));
    assert_eq!(store.importance(store.message(personal).unwrap()), None, "IMAP folders have no marker");
}

#[test]
fn marking_puts_the_label_on_and_off_and_undo_takes_it_back() {
    let mut store = fixture::demo();
    let design = design(&store);
    let undo = store.apply(&MailIntent::one(Action::MarkImportant(false), design), fixture::DAY0).unwrap();
    assert!(!store.message(design).unwrap().is_filed_in(WORK_IMPORTANT));
    assert!(store.messages_in(Scope::Mailbox(DESIGN)).contains(&design), "its other labels stay");
    store.undo(&undo, fixture::DAY0);
    assert_eq!(store.importance(store.message(design).unwrap()), Some(true));

    let personal = first(&store, Scope::Mailbox(PERSONAL_INBOX));
    let refused = store.apply(&MailIntent::one(Action::MarkImportant(true), personal), fixture::DAY0);
    assert!(matches!(refused, Err(StoreError::NoMailboxWithRole { .. })));
}
