use super::*;

/// The files `turns` starts to read, by batch and place, while `takes` says they are waited for.
fn starts(turns: &mut Turns<u8>, takes: impl Fn(&u8, usize) -> Option<u64>) -> Vec<(u8, usize)> {
    turns.next(takes).into_iter().map(|turn| (turn.batch, turn.index)).collect()
}

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

#[test]
fn files_picked_together_are_read_one_after_the_other_and_batches_side_by_side() {
    let mut turns = Turns::default();
    turns.add(1, paths(&["a", "b"]));
    assert_eq!(starts(&mut turns, |_, _| Some(9)), [(1, 0)]);
    turns.add(2, paths(&["c"]));
    assert_eq!(starts(&mut turns, |_, _| Some(9)), [(2, 0)]);
    assert_eq!(starts(&mut turns, |_, _| Some(9)), [], "both still being read");
    turns.came(1, 0);
    assert_eq!(starts(&mut turns, |_, _| Some(9)), [(1, 1)]);
    turns.came(1, 1);
    turns.came(2, 0);
    assert_eq!(starts(&mut turns, |_, _| Some(9)), []);
    assert!(turns.batches.is_empty(), "done with");
}

#[test]
fn a_file_no_longer_waited_for_gives_its_turn_to_the_next() {
    let mut turns = Turns::default();
    turns.add(1, paths(&["stuck", "stopped", "agenda"]));
    assert_eq!(starts(&mut turns, |_, _| Some(9)), [(1, 0)]);
    let waited_for = |_: &u8, index: usize| (index == 2).then_some(9);
    assert_eq!(starts(&mut turns, waited_for), [(1, 2)], "nor does one stopped before its turn have one");
    // It comes back at last, long after.
    turns.came(1, 0);
    assert_eq!(starts(&mut turns, waited_for), [], "the one behind it is still being read");
    // Its composer closed.
    assert_eq!(starts(&mut turns, |_, _| None), []);
    assert!(turns.batches.is_empty());
}

#[test]
fn a_file_is_read_no_further_than_there_is_room_for() {
    let folder = tempfile::tempdir().unwrap();
    let notes = folder.path().join("notes.txt");
    std::fs::write(&notes, "12345").unwrap();
    assert_eq!(read_file(&notes, 5).unwrap().data.len(), 5);
    assert_eq!(read_file(&notes, 4), Err(Unattached::TooLarge("notes.txt".to_owned())));
    assert_eq!(read_file(folder.path(), 5), Err(Unattached::Folder(filename::of_path(folder.path()))));
}
