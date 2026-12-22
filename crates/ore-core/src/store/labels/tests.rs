use crate::fixture::{self, DAY0, DESIGN, PERSONAL_INBOX, RELEASE, WORK_INBOX};
use crate::{Action, Labeled, MailIntent, MailStore, MailboxId, MailboxRole, Message, MessageId, Scope};

/// The two newest messages of an Inbox whose mail has labels: both wear Design, the second Release too.
fn labelled() -> (MailStore, MessageId, MessageId) {
    let mut store = fixture::demo();
    let listed = store.messages_in(Scope::Mailbox(WORK_INBOX)).into_owned();
    let mut label = |id, add: &[_], remove: &[_]| {
        let action = Action::Labels { add: add.to_vec(), remove: remove.to_vec() };
        store.apply(&MailIntent::one(action, id), DAY0).unwrap();
    };
    label(listed[0], &[DESIGN], &[RELEASE]);
    label(listed[1], &[DESIGN, RELEASE], &[]);
    (store, listed[0], listed[1])
}

fn message(store: &MailStore, id: MessageId) -> &Message {
    store.message(id).unwrap()
}

#[test]
fn label_as_lists_the_persons_labels_and_how_many_wear_each() {
    let (store, one, other) = labelled();
    let rows = [vec![message(&store, one)], vec![message(&store, other)]];
    let listed: Vec<(MailboxId, Labeled)> = store.labels_for(&rows).into_iter().map(|(m, l)| (m.id, l)).collect();
    assert!(listed.iter().all(|(id, _)| store.mailbox(*id).unwrap().role == MailboxRole::Custom), "{listed:?}");
    assert!(listed.contains(&(DESIGN, Labeled::Every)));
    assert!(listed.contains(&(RELEASE, Labeled::Some)));
}

#[test]
fn a_conversation_wears_the_labels_of_any_message_of_it() {
    let (store, one, other) = labelled();
    let worn = |messages: &[MessageId]| -> Vec<MailboxId> {
        let messages: Vec<&Message> = messages.iter().map(|id| message(&store, *id)).collect();
        store.labels_of(&messages).into_iter().map(|label| label.id).collect()
    };
    assert_eq!(worn(&[one]), [DESIGN]);
    let both = worn(&[one, other]);
    assert!(both.len() == 2 && both.contains(&DESIGN) && both.contains(&RELEASE), "each once: {both:?}");
}

#[test]
fn mail_in_folders_or_of_two_accounts_or_none_has_no_labels_to_wear() {
    let (store, one, _) = labelled();
    let folder = message(&store, store.messages_in(Scope::Mailbox(PERSONAL_INBOX))[0]);
    assert!(store.labels_for(&[vec![folder]]).is_empty());
    assert!(store.labels_of(&[folder]).is_empty());
    assert!(store.labels_for(&[vec![folder], vec![message(&store, one)]]).is_empty(), "two accounts");
    assert!(store.labels_for(&[vec![message(&store, one)], vec![folder]]).is_empty(), "whichever comes first");
    assert!(store.labels_for(&[]).is_empty() && store.labels_of(&[]).is_empty(), "nothing is chosen");
}
