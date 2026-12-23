use tempfile::TempDir;

use super::*;
use crate::app::APP_ID;

#[cfg(unix)]
const DAY: Duration = Duration::from_hours(24);

/// A copy opened `ago` before `now`, in the folder `folder` of `folders`. Windows won't open a folder
/// as a file, to set its time.
#[cfg(unix)]
fn copy(folders: &Folders, folder: &str, now: SystemTime, ago: Duration) -> PathBuf {
    let folder = folders.opened.join(folder);
    fs::create_dir_all(&folder).unwrap();
    let copy = folder.join("Plan.pdf");
    fs::write(&copy, b"%PDF").unwrap();
    let mut permissions = fs::metadata(&copy).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&copy, permissions).unwrap();
    fs::File::open(folder).unwrap().set_modified(now - ago).unwrap();
    copy
}

#[test]
#[cfg(unix)]
fn a_copy_goes_a_week_after_it_was_last_opened() {
    let root = TempDir::new().unwrap();
    let folders = Folders::of(&AppDirs::rooted(root.path(), APP_ID));
    let now = SystemTime::UNIX_EPOCH + 20_000 * DAY;
    let (old, new) = (copy(&folders, "7-2", now, 8 * DAY), copy(&folders, "8-2", now, 6 * DAY));
    let ahead = copy(&folders, "9-2", now + 2 * DAY, DAY);
    fs::create_dir_all(&folders.saving).unwrap();
    fs::write(folders.saving.join("0"), b"half of it").unwrap();

    folders.tidy(now);
    assert!(!old.parent().unwrap().exists());
    assert!(new.exists(), "the app that shows it still has it");
    assert!(ahead.exists(), "one from before the clock was put right is no older");
    assert!(!folders.saving.exists(), "no save is under way as Ore starts");
    folders.tidy(now);
}

#[test]
fn there_is_nothing_to_tidy_before_anything_was_opened() {
    let root = TempDir::new().unwrap();
    let folders = Folders::of(&AppDirs::rooted(root.path(), APP_ID));
    folders.tidy(SystemTime::UNIX_EPOCH);
    assert!(!folders.files.exists());
}

/// Who may do what with the file or folder at `path`.
#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
#[cfg(unix)]
fn no_one_else_looks_into_the_folders_files_are_written_into() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = TempDir::new().unwrap();
    let folders = Folders::of(&AppDirs::rooted(root.path(), APP_ID));
    make_private(&folders.opened).unwrap();
    assert_eq!((mode(&folders.files), mode(&folders.opened)), (0o700, 0o700));
    // An earlier Ore let everyone.
    fs::set_permissions(&folders.files, fs::Permissions::from_mode(0o755)).unwrap();
    folders.tidy(SystemTime::UNIX_EPOCH);
    assert_eq!(mode(&folders.files), 0o700);
}
