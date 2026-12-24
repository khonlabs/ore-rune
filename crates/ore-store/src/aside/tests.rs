use std::fs;
use std::path::Path;

use ore_core::fixture;

use super::*;
use crate::Database;

const STAMP: &str = "2026-12-05 19.30.07";

/// What the files in `folder` hold, by name, in name order.
fn contents(folder: &Path) -> Vec<(String, String)> {
    let mut files: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let held = fs::read_to_string(entry.path()).unwrap_or_default();
            (entry.file_name().to_string_lossy().into_owned(), held)
        })
        .collect();
    files.sort();
    files
}

fn owned(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files.iter().map(|(name, held)| ((*name).to_owned(), (*held).to_owned())).collect()
}

#[test]
fn the_database_and_its_companions_move_into_a_backup_and_a_new_one_opens_in_their_place() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    fs::write(&path, "damaged").unwrap();
    fs::write(folder.path().join("Mail.sqlite-wal"), "log").unwrap();
    fs::write(folder.path().join("Mail.sqlite-shm"), "index").unwrap();
    fs::write(folder.path().join("Notes.txt"), "someone else's").unwrap();

    let backup = Database::set_aside(&path, STAMP).unwrap().unwrap();
    assert_eq!(backup, folder.path().join("Backups").join(format!("Mail {STAMP}")));
    assert_eq!(
        contents(&backup),
        owned(&[("Mail.sqlite", "damaged"), ("Mail.sqlite-shm", "index"), ("Mail.sqlite-wal", "log")])
    );
    assert_eq!(
        contents(folder.path()),
        owned(&[("Backups", ""), ("Mail.sqlite.lock", ""), ("Notes.txt", "someone else's")]),
        "only the database's own files moved, not the lock that keeps it to one Ore"
    );

    let mut database = Database::open(&path).unwrap();
    assert!(database.kept().unwrap().accounts.is_empty(), "a new database, empty");
    database.save(&fixture::demo().take_changes()).unwrap();
}

#[test]
fn a_second_backup_in_the_same_second_gets_a_name_of_its_own() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    fs::write(&path, "first").unwrap();
    let first = Database::set_aside(&path, STAMP).unwrap().unwrap();
    fs::write(&path, "second").unwrap();
    let second = Database::set_aside(&path, STAMP).unwrap().unwrap();

    assert_eq!(second, folder.path().join("Backups").join(format!("Mail {STAMP} 2")));
    assert_eq!(contents(&first), owned(&[("Mail.sqlite", "first")]));
    assert_eq!(contents(&second), owned(&[("Mail.sqlite", "second")]));
}

#[test]
fn with_no_database_there_nothing_is_made() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(Database::set_aside(&folder.path().join("Mail.sqlite"), STAMP).unwrap(), None);
    assert!(contents(folder.path()).is_empty(), "no backup folder");
}

#[test]
fn when_the_backup_folder_cant_be_made_nothing_moves() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    fs::write(&path, "damaged").unwrap();
    // A file where the folder of backups would go.
    fs::write(folder.path().join("Backups"), "in the way").unwrap();

    let Err(Error::Move(why)) = Database::set_aside(&path, STAMP) else { panic!("it can't be set aside") };
    assert!(why.ends_with("Nothing was moved"), "{why}");
    assert_eq!(fs::read_to_string(&path).unwrap(), "damaged");
}

#[test]
fn a_move_cut_short_puts_back_what_had_moved_and_takes_its_folder_away() {
    let folder = tempfile::tempdir().unwrap();
    let backup = folder.path().join("Backups").join(format!("Mail {STAMP}"));
    fs::create_dir_all(&backup).unwrap();
    let (from, to) = (folder.path().join("Mail.sqlite"), backup.join("Mail.sqlite"));
    fs::write(&to, "damaged").unwrap();

    let Error::Move(why) = put_back(&[(from.clone(), to)], &backup, "Moving Mail.sqlite-wal failed".to_owned()) else {
        panic!("a move error")
    };
    assert_eq!(why, "Moving Mail.sqlite-wal failed. Nothing was moved");
    assert_eq!(fs::read_to_string(&from).unwrap(), "damaged");
    assert!(!backup.exists(), "the empty backup is gone");
}

#[test]
fn what_cant_be_put_back_is_named_and_kept_in_the_backup() {
    let folder = tempfile::tempdir().unwrap();
    let backup = folder.path().join("Backups").join(format!("Mail {STAMP}"));
    fs::create_dir_all(&backup).unwrap();
    // Its folder is gone: there is nowhere to put it back.
    let (from, to) = (folder.path().join("Gone").join("Mail.sqlite"), backup.join("Mail.sqlite"));
    fs::write(&to, "damaged").unwrap();

    let Error::Move(why) = put_back(&[(from, to.clone())], &backup, "Moving Mail.sqlite-wal failed".to_owned()) else {
        panic!("a move error")
    };
    assert!(why.starts_with("Moving Mail.sqlite-wal failed. Ore couldn’t move back "), "{why}");
    assert!(why.contains(&to.display().to_string()), "{why}");
    assert_eq!(fs::read_to_string(&to).unwrap(), "damaged", "kept where it is");
}
