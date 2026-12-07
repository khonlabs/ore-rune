use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

/// A folder of the test's own, empty, under the system's temporary folder.
fn folder(name: &str) -> PathBuf {
    static MADE: AtomicU64 = AtomicU64::new(0);
    let made = MADE.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("ore-update-{name}-{}-{made}", std::process::id()));
    fs::remove_dir_all(&path).ok();
    fs::create_dir_all(&path).unwrap();
    path
}

/// An app at `path` whose executable says `says`.
fn app(path: &Path, says: &str) {
    fs::create_dir_all(path.join("Contents/MacOS")).unwrap();
    fs::write(path.join("Contents/MacOS/ore"), says).unwrap();
}

fn says(path: &Path) -> String {
    fs::read_to_string(path.join("Contents/MacOS/ore")).unwrap()
}

fn never_copies(_: &Path, _: &Path) -> io::Result<()> {
    panic!("a rename on one volume needs no copy")
}

/// What `folder` holds, by name, the hidden included.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

#[test]
fn an_unpacked_update_holds_one_app() {
    let unpacked = folder("one");
    app(&unpacked.join("Ore.app"), "new");
    fs::write(unpacked.join("README"), "not an app").unwrap();
    assert_eq!(the_app(&unpacked), Ok(unpacked.join("Ore.app")));

    app(&unpacked.join("Other.app"), "other");
    assert_eq!(the_app(&unpacked), Err("the update holds 2 apps, not one".to_owned()));

    let empty = folder("none");
    assert_eq!(the_app(&empty), Err("the update holds 0 apps, not one".to_owned()));
}

#[cfg(unix)]
#[test]
fn a_link_to_an_app_is_no_app() {
    let elsewhere = folder("elsewhere");
    app(&elsewhere.join("Ore.app"), "elsewhere");
    let unpacked = folder("linked");
    std::os::unix::fs::symlink(elsewhere.join("Ore.app"), unpacked.join("Ore.app")).unwrap();
    assert!(the_app(&unpacked).is_err());
}

#[test]
fn the_update_takes_the_apps_place_and_the_old_copy_goes() {
    let applications = folder("applications");
    let staging = folder("staging");
    let dest = applications.join("Ore.app");
    app(&dest, "old");
    app(&staging.join("Ore.app"), "new");

    swap(&staging.join("Ore.app"), &dest, never_copies).unwrap();

    assert_eq!(says(&dest), "new");
    assert_eq!(names(&applications), ["Ore.app"], "nothing left beside it");
    assert!(names(&staging).is_empty(), "the update moved, not copied");
}

#[test]
fn a_missing_update_leaves_the_app_where_it_was() {
    let applications = folder("missing");
    let dest = applications.join("Ore.app");
    app(&dest, "old");

    let err = swap(&applications.join("Gone.app"), &dest, never_copies).unwrap_err();

    assert!(err.contains("beside Ore"), "{err}");
    assert_eq!(says(&dest), "old");
    assert_eq!(names(&applications), ["Ore.app"]);
}

#[test]
fn an_app_that_cant_move_aside_stays_and_the_update_is_cleared_away() {
    let applications = folder("stuck");
    let staging = folder("stuck-staging");
    let dest = applications.join("Ore.app");
    app(&staging.join("Ore.app"), "new");

    // No app at `dest` to move aside.
    let err = swap(&staging.join("Ore.app"), &dest, never_copies).unwrap_err();

    assert!(err.contains("move this copy of Ore aside"), "{err}");
    assert!(names(&applications).is_empty(), "the update brought beside it is gone again");
}
