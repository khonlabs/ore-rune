use super::*;

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_800_000_000 + seconds).unwrap()
}

/// How many seconds a draft that comes to `size` bytes, being written since `since`, waits after a
/// save at `saved`.
fn waits(size: u64, since: i64, saved: i64) -> i64 {
    Hold::Writing { since: at(since) }.until(at(saved), size).duration_since(at(saved)).as_secs()
}

#[test]
fn the_more_there_is_to_send_the_longer_a_save_waits_for_the_next() {
    assert_eq!(waits(20_000, 0, 0), 5);
    assert_eq!(waits(1_900_000, 0, 0), 5);
    assert_eq!(waits(10_000_000, 0, 0), 50);
    assert_eq!(waits(34_000_000, 0, 0), 170);
    assert_eq!(waits(200_000_000, 0, 0), 300, "and never longer than five minutes");
    assert_eq!(waits(u64::MAX, 0, 0), 300);
}

#[test]
fn a_save_waits_no_longer_than_so_many_holds_after_the_first_its_server_lacks() {
    assert_eq!(waits(20_000, 0, 58), 2);
    assert_eq!(waits(10_000_000, 0, 140), 10);
    assert!(waits(10_000_000, 0, 160) <= 0, "it is due");
}

#[test]
fn a_draft_the_person_is_done_with_waits_for_nothing_until_they_write_it_again() {
    assert_eq!(Hold::Done.until(at(3), 34_000_000), at(3));
    assert_eq!(Hold::Done.goes_on(at(9)), Hold::Writing { since: at(9) });
    assert_eq!(Hold::Writing { since: at(1) }.goes_on(at(9)), Hold::Writing { since: at(1) });
    assert_eq!(Hold::Writing { since: at(1) }.handed_out(at(9)), Hold::Writing { since: at(9) });
    assert_eq!(Hold::Done.handed_out(at(9)), Hold::Done);
}
