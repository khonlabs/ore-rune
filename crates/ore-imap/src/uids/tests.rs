use super::{UidRange, UidSet};

#[test]
fn uids_make_as_few_ranges_as_they_can() {
    let set = UidSet::of([9, 3, 4, 5, 7, 4, 0]);
    assert_eq!(set.to_string(), "3:5,7,9", "sorted, without repeats or 0");
    assert_eq!(UidSet::of([1]).to_string(), "1");
    assert!(UidSet::of([]).is_empty());
}

#[test]
fn every_uid_from_one_on_runs_to_the_largest_there_can_be() {
    let set = UidSet::starting_at(120);
    assert_eq!(set.to_string(), "120:4294967295");
    assert!(set.contains(120) && set.contains(u32::MAX));
    assert!(!set.contains(119), "unlike 120:*, which takes in the newest message however old");
    assert_eq!(UidSet::starting_at(0).to_string(), "1:4294967295");
}

#[test]
fn ranges_a_server_writes_backwards_run_upwards() {
    let set = UidSet::of_ranges(vec![UidRange { first: 7, last: 4 }]);
    assert_eq!(set.to_string(), "4:7");
    assert_eq!(set.uids().collect::<Vec<_>>(), [4, 5, 6, 7]);
}

#[test]
fn a_set_goes_in_as_many_commands_as_keep_each_line_short() {
    let set = UidSet::of((0..1_000).map(|n| u32::MAX - 2 * n));
    let parts: Vec<UidSet> = set.per_command().collect();
    assert!(parts.len() > 1 && parts.iter().all(|part| part.to_string().len() < 8_000));
    assert_eq!(parts.iter().flat_map(UidSet::uids).collect::<Vec<_>>(), set.uids().collect::<Vec<_>>());

    assert_eq!(UidSet::starting_at(1).per_command().count(), 1, "however many messages a range takes in");
    assert_eq!(UidSet::default().per_command().count(), 0);
}

#[test]
fn a_set_holds_what_its_ranges_take_in() {
    let set = UidSet::of([2, 3, 10]);
    assert!(set.contains(2) && set.contains(3) && set.contains(10));
    assert!(!set.contains(1) && !set.contains(4) && !set.contains(11));
    assert_eq!(set.ranges(), [UidRange { first: 2, last: 3 }, UidRange { first: 10, last: 10 }]);
}

#[test]
fn the_largest_uid_ends_a_range() {
    assert_eq!(UidSet::of([u32::MAX - 1, u32::MAX]).to_string(), "4294967294:4294967295");
}

#[test]
fn a_set_may_go_on_from_a_uid_however_new() {
    assert_eq!(UidSet::of([3, 4]).and_from(9).to_string(), "3:4,9:4294967295");
    assert_eq!(UidSet::default().and_from(0).to_string(), "1:4294967295");
}

#[test]
fn a_set_splits_where_a_server_stopped() {
    let set = UidSet::of([1, 2, 5, 6, 7, 9]);
    let parts = |uid| {
        let (older, newer) = set.split_at(uid);
        (older.to_string(), newer.to_string())
    };
    assert_eq!(parts(6), ("1:2,5".to_owned(), "6:7,9".to_owned()));
    assert_eq!(parts(3), ("1:2".to_owned(), "5:7,9".to_owned()));
    assert_eq!(parts(1), (String::new(), "1:2,5:7,9".to_owned()));
    assert_eq!(parts(10), ("1:2,5:7,9".to_owned(), String::new()));
}
