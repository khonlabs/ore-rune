use ore_core::Timestamp;

use super::*;
use crate::gmail::testing::{self, Gmail, message};
use crate::session::known;

#[test]
fn a_messages_category_is_the_one_gmail_labels_it_with_else_primary() {
    let of = |labels: &[&str]| super::of(&labels.iter().map(|label| (*label).to_owned()).collect::<Vec<_>>());
    assert_eq!(of(&["INBOX", "CATEGORY_SOCIAL", "UNREAD"]), Category::Social);
    assert_eq!(of(&["CATEGORY_FORUMS"]), Category::Forums);
    assert_eq!(of(&["INBOX", "CATEGORY_PERSONAL"]), Category::Primary);
    assert_eq!(of(&["INBOX", "Label_1"]), Category::Primary, "none of them: what Gmail shows under Primary");
}

#[test]
fn every_known_message_is_sorted_as_gmail_has_it_however_many_there_are() {
    let gmail = Gmail::new();
    let put = |n: i64, labels: &[&str]| {
        let source = message("Shop <no-reply@shop.example>", "Receipt", &format!("{n}@shop.example"));
        RemoteRef::new(gmail.put(&source, labels, Timestamp::from_second(1_796_600_000 + n).unwrap()))
    };
    let updates: Vec<RemoteRef> = (0..501).map(|n| put(n, &["INBOX", "CATEGORY_UPDATES"])).collect();
    let spam = put(600, &["SPAM", "CATEGORY_PROMOTIONS"]);
    let primary = put(601, &["INBOX"]);
    let unknown = put(602, &["INBOX", "CATEGORY_SOCIAL"]);

    let known = known(updates.iter().chain([&spam, &primary]).cloned());
    let sorted: HashMap<RemoteRef, Category> =
        super::sorted(&testing::account(&gmail).api, &known).unwrap().into_iter().collect();
    assert!(updates.iter().all(|message| sorted[message] == Category::Updates), "the second page's too");
    assert_eq!((sorted[&spam], sorted[&primary]), (Category::Promotions, Category::Primary));
    assert!(!sorted.contains_key(&unknown), "mail Ore lacks comes with its own");
    assert_eq!(gmail.asked().len(), 5, "a page for each category, two for the one with more");
}
