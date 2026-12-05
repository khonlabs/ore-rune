use ore_core::{Action, MailIntent, MailStore, MessageId, Scope, fixture};
use rune::Tx;

use super::*;

struct Host {
    store: MailStore,
    scope: Scope,
    selected: Option<MessageId>,
    list: MessageList,
}

impl MessageListHost for Host {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn scope(&self) -> Scope {
        self.scope
    }

    fn selected_message(&self) -> Option<MessageId> {
        self.selected
    }

    fn select_message(&mut self, message: MessageId, _: &mut Tx) {
        self.selected = Some(message);
    }

    fn message_list(&self) -> &MessageList {
        &self.list
    }
}

fn host(scope: Scope) -> Host {
    Host { store: fixture::demo(), scope, selected: None, list: MessageList::default() }
}

#[test]
fn rows_follow_the_scope_and_the_store() {
    let mut host = host(Scope::AllInboxes);
    let inboxes = rows(&host);
    assert_eq!(*inboxes, host.store.messages_in(Scope::AllInboxes).into_owned());
    assert!(Rc::ptr_eq(&inboxes, &rows(&host)), "unchanged, the rows are reused");

    host.store.apply(&MailIntent::one(Action::Archive, inboxes[0])).unwrap();
    assert_eq!(rows(&host).len(), inboxes.len() - 1);
    host.scope = Scope::Flagged;
    assert_eq!(*rows(&host), host.store.messages_in(Scope::Flagged).into_owned());
}

#[test]
fn stepping_stops_at_either_end() {
    let mut host = host(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let ids = rows(&host);
    let mut tx = Tx::default();
    assert!(step(&mut host, -1, &mut tx));
    assert_eq!(host.selected, ids.last().copied(), "up from nothing selects the last");
    assert!(!step(&mut host, 1, &mut tx));
    assert!(step(&mut host, -5, &mut tx));
    assert_eq!(host.selected, ids.first().copied());
    assert!(!step(&mut host, -1, &mut tx));
}

#[test]
fn a_message_that_leaves_falls_back_on_the_row_below_or_above() {
    let host = host(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let ids = rows(&host);
    assert_eq!(neighbour(&host, ids[0]), Some(ids[1]));
    assert_eq!(neighbour(&host, ids[ids.len() - 1]), Some(ids[ids.len() - 2]));
    assert_eq!(neighbour(&host, MessageId(404)), None);
}
