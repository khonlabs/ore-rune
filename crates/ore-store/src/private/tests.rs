use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use ore_core::fixture;

use crate::Database;

/// What everyone may do with what is at `path`.
fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// The database at `path` with mail in it, open, so its log is beside it.
fn with_mail(path: &Path) -> Database {
    let mut db = Database::open(path).unwrap();
    db.save(&fixture::demo().take_changes()).unwrap();
    db
}

#[test]
fn others_on_this_computer_cant_read_the_mail_nor_the_log_of_its_writes() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("com.khonlabs.ore/Mail.sqlite");
    let _db = with_mail(&path);
    assert_eq!(mode(path.parent().unwrap()), 0o700);
    assert_eq!([mode(&path), mode(&path.with_file_name("Mail.sqlite-wal"))], [0o600; 2]);
}

#[test]
fn mail_an_older_ore_left_open_to_others_is_closed_to_them() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("Mail.sqlite");
    let log = path.with_file_name("Mail.sqlite-wal");
    // As Ore stops in the middle of its work: its log is still there.
    std::mem::forget(with_mail(&path));
    for file in [&path, &log] {
        fs::set_permissions(file, fs::Permissions::from_mode(0o644)).unwrap();
    }
    let db = Database::open(&path).unwrap();
    assert_eq!([mode(&path), mode(&log)], [0o600; 2]);
    assert!(!db.load().unwrap().messages.is_empty(), "and it is all there");
}
