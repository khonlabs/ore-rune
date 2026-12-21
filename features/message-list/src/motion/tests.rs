use std::rc::Rc;

use ore_core::{Gathering, MailStore, MailboxId, MessageId, Scope, SearchQuery};

use super::Shown;
use crate::List;

const INBOX: Scope = Scope::Mailbox(MailboxId(1));

fn rows(ids: &[u64]) -> Rc<Gathering> {
    let listed: Vec<MessageId> = ids.iter().copied().map(MessageId).collect();
    Rc::new(MailStore::new().gather_by_message(&listed))
}

fn listing(scope: Scope, ids: &[u64]) -> Shown {
    Shown { list: List::Scope(scope, None), query: None, rows: rows(ids), top: None }
}

fn search(query: &str, ids: &[u64]) -> Shown {
    Shown { list: List::Search, query: Some(Rc::new(SearchQuery::parse(query))), rows: rows(ids), top: None }
}

#[test]
fn rows_coming_going_or_changing_order_glide() {
    let before = listing(INBOX, &[3, 2, 1]);
    assert!(before.moves_to(&listing(INBOX, &[4, 3, 2, 1])), "new mail on top");
    assert!(before.moves_to(&listing(INBOX, &[3, 1])), "one gone");
    assert!(before.moves_to(&listing(INBOX, &[3, 2, 1, 0])), "older mail under the last");
    assert!(before.moves_to(&listing(INBOX, &[2, 3, 1])), "another order");
    assert!(listing(INBOX, &[]).moves_to(&listing(INBOX, &[1])), "the first to an empty mailbox");
    assert!(search("from:ploy", &[2]).moves_to(&search("from:ploy", &[2, 1])), "the servers' hits joining");
}

#[test]
fn another_list_crossfades_in() {
    assert!(listing(INBOX, &[1]).moves_to(&listing(Scope::AllInboxes, &[1])), "another mailbox, the same mail");
    assert!(listing(INBOX, &[2, 1]).moves_to(&search("from:ploy", &[1])), "a search's results coming in");
    assert!(search("from:ploy", &[1]).moves_to(&listing(INBOX, &[2, 1])), "the search ended");
}

#[test]
fn an_edited_search_swaps_its_rows_at_once() {
    assert!(!search("from:ploy", &[2, 1]).moves_to(&search("from:ploy is:unread", &[2])));
}

#[test]
fn the_same_rows_stay_still_however_they_look() {
    assert!(!listing(INBOX, &[2, 1]).moves_to(&listing(INBOX, &[2, 1])));
    assert!(!search("from:ploy", &[2, 1]).moves_to(&search("from:ploy", &[2, 1])));
}
