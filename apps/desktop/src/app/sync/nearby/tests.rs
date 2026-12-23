use ore_core::MessageId;
use ore_core::selection::Rows;

use super::{Nearby, beside};

fn rows(count: u64) -> Rows {
    Rows::from((1..=count).map(MessageId).collect::<Vec<_>>())
}

#[test]
fn the_rows_beside_the_one_open_come_nearest_first_the_one_after_before_the_one_before() {
    let rows = rows(5);
    assert_eq!(beside(MessageId(3), &rows), [MessageId(4), MessageId(2), MessageId(5), MessageId(1)]);
    assert_eq!(beside(MessageId(1), &rows), [MessageId(2), MessageId(3)], "none before the first");
    assert_eq!(beside(MessageId(5), &rows), [MessageId(4), MessageId(3)], "none after the last");
    assert_eq!(beside(MessageId(9), &rows), [], "a message with no place in the list");
    assert_eq!(beside(MessageId(1), &self::rows(1)), [], "a row alone");
    let around_a_gap = Rows::new([1, 2, 4, 5].map(MessageId).to_vec(), Some(2));
    let near = [MessageId(4), MessageId(2), MessageId(5), MessageId(1)];
    assert_eq!(beside(MessageId(3), &around_a_gap), near, "where its row would be, the list not showing it");
}

#[test]
fn the_rows_beside_are_looked_at_once_each_time_the_message_open_changes() {
    let mut nearby = Nearby::default();
    assert_eq!(nearby.moved(None), None, "nothing open");
    assert_eq!(nearby.moved(Some(MessageId(2))), Some(MessageId(2)));
    assert_eq!(nearby.moved(Some(MessageId(2))), None, "the same message, still open");
    assert_eq!(nearby.moved(Some(MessageId(3))), Some(MessageId(3)));
    assert_eq!(nearby.moved(None), None, "closed");
    assert_eq!(nearby.moved(Some(MessageId(3))), Some(MessageId(3)), "open again");
}
