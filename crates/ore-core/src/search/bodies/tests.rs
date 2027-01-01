use super::*;
use crate::search::SearchQuery;

/// The one needle that a search for `typed` looks for in bodies.
fn needle(typed: &str) -> Needle {
    let needles = SearchQuery::parse(typed).body_needles();
    let [needle] = &needles[..] else { panic!("{typed} is one word") };
    needle.clone()
}

#[test]
fn hits_hold_the_messages_given_and_no_other() {
    let given = [0, 1, 63, 64, 130, 4_000_000_000, u64::MAX];
    let (lunch, dinner) = (needle("lunch"), needle("dinner"));
    let mut hits = BodyHits::default();
    hits.insert(lunch.clone(), given.map(MessageId));
    hits.insert(dinner.clone(), []);

    for id in given.into_iter().flat_map(|id| [id.saturating_sub(1), id, id.saturating_add(1), id ^ 64]) {
        assert_eq!(hits.has(MessageId(id), &lunch), given.contains(&id), "{id}");
        assert!(!hits.has(MessageId(id), &dinner), "{id}");
    }
    assert!(!hits.has(MessageId(1), &needle("supper")), "it was never looked up");
}
