use super::*;
use crate::fixture::{
    self, DAY0, DESIGN, PERSONAL_ARCHIVE, PERSONAL_DRAFTS, PERSONAL_INBOX, PERSONAL_JUNK, PERSONAL_SENT,
    PERSONAL_TRASH, RECEIPTS, RELEASE, WORK_ALL_MAIL, WORK_DRAFTS, WORK_IMPORTANT, WORK_INBOX, WORK_SENT, WORK_SPAM,
    WORK_STARRED, WORK_TRASH,
};

/// The newest message `mailbox` lists.
fn newest(store: &MailStore, mailbox: MailboxId) -> MessageId {
    store.messages_in(Scope::Mailbox(mailbox))[0]
}

/// What letting go of `message` alone on `to`, carried out of `open`, does.
fn let_go(store: &MailStore, message: MessageId, to: MailboxId, open: MailboxId) -> Option<Action> {
    let intent = store.file_into(&[message], to, Scope::Mailbox(open), &[message])?;
    assert_eq!(intent.messages, [message]);
    Some(intent.action)
}

/// Where `message` is filed once `action` is done to it.
fn filed(store: &MailStore, message: MessageId, action: Action) -> Vec<MailboxId> {
    let mut store = store.clone();
    store.apply(&MailIntent::one(action, message), DAY0).unwrap();
    store.message(message).unwrap().mailboxes.clone()
}

#[test]
fn where_mail_lives_in_folders_each_mailbox_does_what_its_role_says() {
    let store = fixture::demo();
    let message = newest(&store, PERSONAL_INBOX);
    let on = |to| let_go(&store, message, to, PERSONAL_INBOX);
    assert_eq!(on(PERSONAL_ARCHIVE), Some(Action::Archive));
    assert_eq!(on(PERSONAL_JUNK), Some(Action::MarkJunk));
    assert_eq!(on(PERSONAL_TRASH), Some(Action::Trash));
    assert_eq!(on(RECEIPTS), Some(Action::Move { to: RECEIPTS, from: Some(PERSONAL_INBOX) }));
    assert_eq!(filed(&store, message, on(RECEIPTS).unwrap()), [RECEIPTS]);

    assert_eq!(on(PERSONAL_INBOX), None, "it is there already");
    assert_eq!(on(PERSONAL_SENT), None);
    assert_eq!(on(PERSONAL_DRAFTS), None);

    let mut junked = store.clone();
    junked.apply(&MailIntent::one(Action::MarkJunk, message), DAY0).unwrap();
    assert_eq!(let_go(&junked, message, PERSONAL_INBOX, PERSONAL_JUNK), Some(Action::MoveToInbox));
}

#[test]
fn where_mail_has_labels_a_label_takes_the_open_mailboxs_place() {
    let store = fixture::demo();
    let message = newest(&store, DESIGN);
    let on = |to| let_go(&store, message, to, DESIGN);
    let moved = on(RELEASE);
    assert_eq!(moved, Some(Action::Move { to: RELEASE, from: Some(DESIGN) }));
    assert_eq!(filed(&store, message, moved.unwrap()).iter().filter(|m| [DESIGN, WORK_INBOX].contains(m)).count(), 0);
    assert_eq!(on(WORK_SPAM), Some(Action::MarkJunk));
    assert_eq!(on(WORK_TRASH), Some(Action::Trash));
    assert_eq!(on(DESIGN), None, "it wears the label already");
    for derived in [WORK_STARRED, WORK_IMPORTANT, WORK_ALL_MAIL, WORK_SENT, WORK_DRAFTS] {
        assert_eq!(on(derived), None, "{derived:?}");
    }
}

#[test]
fn mail_carried_out_of_a_view_across_accounts_leaves_no_label_behind_it() {
    let store = fixture::demo();
    let message = newest(&store, WORK_INBOX);
    let intent = store.file_into(&[message], RELEASE, Scope::AllInboxes, &[message]).unwrap();
    assert_eq!(intent.action, Action::Move { to: RELEASE, from: None });
    assert!(!filed(&store, message, intent.action).contains(&WORK_INBOX), "it leaves the Inbox as it moves");
}

#[test]
fn a_mailbox_takes_no_mail_of_another_account_even_among_its_own() {
    let store = fixture::demo();
    let (home, work) = (newest(&store, PERSONAL_INBOX), newest(&store, WORK_INBOX));
    for carried in [vec![work], vec![home, work]] {
        for to in [RECEIPTS, PERSONAL_TRASH, PERSONAL_ARCHIVE] {
            assert_eq!(store.file_into(&carried, to, Scope::AllInboxes, &carried), None);
        }
    }
    assert_eq!(store.file_into(&[], RECEIPTS, Scope::AllInboxes, &[]), None, "nothing is carried");
    assert_eq!(store.file_into(&[home], MailboxId(999), Scope::AllInboxes, &[home]), None, "no such mailbox");
}

#[test]
fn what_nothing_would_come_of_is_not_taken() {
    let mut store = fixture::demo();
    // The person's own mail in Sent stays there as it is archived, so Archive does nothing to it.
    let sent = newest(&store, PERSONAL_SENT);
    assert_eq!(let_go(&store, sent, PERSONAL_ARCHIVE, PERSONAL_SENT), None);
    // One already there among others that aren't goes along.
    let pair = [newest(&store, PERSONAL_INBOX), store.messages_in(Scope::Mailbox(PERSONAL_INBOX))[1]];
    store.apply(&MailIntent::one(Action::Trash, pair[0]), DAY0).unwrap();
    let intent = store.file_into(&pair, PERSONAL_TRASH, Scope::AllMail, &pair).unwrap();
    assert_eq!((intent.action, intent.messages), (Action::Trash, pair.to_vec()));
}

#[test]
fn trash_takes_the_whole_conversation_and_a_folder_only_what_is_carried() {
    let store = fixture::demo();
    let sent = store
        .messages_in(Scope::Mailbox(WORK_SENT))
        .iter()
        .copied()
        .find(|id| store.conversation_at(*id).len() > 1)
        .expect("the person answered a conversation");
    let conversation = store.conversation_at(sent);
    let carried: Vec<MessageId> = conversation.iter().copied().filter(|id| *id != sent).collect();
    let into = |to| store.file_into(&carried, to, Scope::Mailbox(WORK_INBOX), &conversation).unwrap().messages;
    let mut thrown = into(WORK_TRASH);
    thrown.sort_unstable();
    let mut whole = conversation.clone();
    whole.sort_unstable();
    assert_eq!(thrown, whole, "the person’s replies go with it");
    assert_eq!(into(RELEASE), carried);
}
