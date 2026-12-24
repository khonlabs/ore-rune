use super::*;
use crate::fixture::{PERSONAL, PERSONAL_INBOX, WORK};
use crate::{MailStore, fixture};

fn answer(own: &str, answered: &str) -> NewMessage {
    NewMessage {
        account: PERSONAL,
        mailboxes: vec![PERSONAL_INBOX],
        from: Address::new("Anan", "anan@list.example").into(),
        to: [Address::email("club@list.example"), Address::email("nok@example.com")].into(),
        message_id: Some(own.into()),
        in_reply_to: Some(answered.into()),
        references: [answered.into()].into(),
        list_id: Some("club.list.example".into()),
        ..NewMessage::default()
    }
}

#[test]
fn what_one_message_after_another_says_is_kept_once() {
    let mut store = fixture::demo();
    let first = store.ingest(answer("a@list.example", "z@list.example")).unwrap();
    let second = store.ingest(answer("b@list.example", "a@list.example")).unwrap();
    let [first, second] = [first, second].map(|id| store.message(id).unwrap());
    assert!(Arc::ptr_eq(&first.from, &second.from));
    assert!(Arc::ptr_eq(&first.to, &second.to));
    let [Some(list), Some(same)] = [&first.list_id, &second.list_id] else { panic!("both came through it") };
    assert!(Arc::ptr_eq(list, same));
    let [Some(own), Some(answered)] = [&first.message_id, &second.in_reply_to] else { panic!("both are named") };
    assert!(Arc::ptr_eq(own, answered) && Arc::ptr_eq(own, &second.references[0]));
    assert!(Arc::ptr_eq(&first.mailboxes, &second.mailboxes));
}

#[test]
fn a_message_names_another_as_it_wrote_it() {
    let mut store = fixture::demo();
    let first = store.ingest(answer("Plan@list.example", "z@list.example")).unwrap();
    let second = store.ingest(answer("b@list.example", "<PLAN@LIST.example>")).unwrap();
    let [first, second] = [first, second].map(|id| store.message(id).unwrap());
    assert_eq!(second.in_reply_to.as_deref(), Some("PLAN@LIST.example"), "in its own case, without brackets");
    assert_eq!(second.references[..], [Arc::from("PLAN@LIST.example")]);
    assert_eq!(first.thread, second.thread, "which names it all the same");
}

#[test]
fn a_removed_accounts_people_are_forgotten_with_it() {
    let mut store = fixture::demo();
    store.ingest(answer("a@list.example", "z@list.example")).unwrap();
    store.remove_account(PERSONAL).unwrap();
    let is_known = |store: &MailStore, email: &str| store.alike.senders.iter().any(|sender| sender.is(email));
    assert!(!is_known(&store, "anan@list.example") && !store.alike.senders.is_empty(), "the other's people stay");
    store.remove_account(WORK).unwrap();
    assert!(
        store.alike.senders.is_empty() && store.alike.recipients.is_empty() && store.alike.mailing_lists.is_empty()
    );
}
