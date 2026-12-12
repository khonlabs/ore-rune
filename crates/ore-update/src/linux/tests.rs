use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

/// A folder of the test's own, empty, under the system's temporary folder.
fn folder(name: &str) -> PathBuf {
    static MADE: AtomicU64 = AtomicU64::new(0);
    let made = MADE.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("ore-update-linux-{name}-{}-{made}", std::process::id()));
    fs::remove_dir_all(&path).ok();
    fs::create_dir_all(&path).unwrap();
    path
}

fn source() -> Source {
    Source { feed: String::new(), bundle_id: "com.khonlabs.ore".to_owned(), team: String::new() }
}

/// The start of an AppImage of the second type, and then `rest`.
fn appimage_bytes(rest: &[u8]) -> Vec<u8> {
    let mut bytes = b"\x7fELF\x02\x01\x01\x00AI\x02\x00\x00\x00\x00\x00".to_vec();
    bytes.extend_from_slice(rest);
    bytes
}

#[test]
fn a_copy_runs_from_the_appimage_whose_mount_holds_its_program() {
    let exe = Path::new("/tmp/.mount_OreAbCd/usr/bin/ore");
    let found = appimage(Some("/home/kim/Apps/Ore.AppImage".into()), Some("/tmp/.mount_OreAbCd".into()), exe);
    assert_eq!(found, Some(PathBuf::from("/home/kim/Apps/Ore.AppImage")));
}

#[test]
fn a_copy_another_appimage_started_isnt_that_appimage() {
    // Ore run by `cargo` from a terminal another AppImage opened: its variables are passed on.
    let exe = Path::new("/home/kim/ore/target/debug/ore");
    assert_eq!(appimage(Some("/home/kim/Apps/Term.AppImage".into()), Some("/tmp/.mount_TermXy".into()), exe), None);
    // Nor is one whose mount is only a name's start, or no mount at all.
    let beside = Path::new("/tmp/.mount_OreAbCdEf/usr/bin/ore");
    assert_eq!(appimage(Some("/home/kim/Ore.AppImage".into()), Some("/tmp/.mount_OreAbCd".into()), beside), None);
    let exe = Path::new("/tmp/.mount_OreAbCd/usr/bin/ore");
    assert_eq!(appimage(Some("/home/kim/Ore.AppImage".into()), None, exe), None);
    assert_eq!(appimage(None, Some("/tmp/.mount_OreAbCd".into()), exe), None);
    assert_eq!(appimage(Some("Ore.AppImage".into()), Some("/tmp/.mount_OreAbCd".into()), exe), None);
    assert_eq!(appimage(Some("/home/kim/Ore.AppImage".into()), Some("tmp/.mount_OreAbCd".into()), exe), None);
}

#[test]
fn a_download_unpacks_as_the_appimage_to_run() {
    let staging = folder("unpack");
    let (archive, unpacked) = (staging.join("update.zip"), staging.join("unpacked"));
    fs::create_dir_all(&unpacked).unwrap();
    fs::write(&archive, appimage_bytes(b"squashfs")).unwrap();
    unpack(&archive, &unpacked).unwrap();

    let app = the_app(&unpacked).unwrap();
    assert_eq!(app, unpacked.join("Ore.AppImage"));
    assert!(!archive.exists());
    assert_eq!(fs::metadata(&app).unwrap().permissions().mode() & 0o777, 0o755);
    assert_eq!(check(&app, Path::new("/home/kim/Ore.AppImage"), &source(), "0.2.0"), Ok(()));
    assert_eq!(recheck(&app, Path::new("/home/kim/Ore.AppImage"), &source()), Ok(()));
}

#[test]
fn only_an_appimage_goes_in() {
    let staging = folder("check");
    let running = Path::new("/home/kim/Ore.AppImage");
    let program = staging.join("Ore.AppImage");
    for not in [b"\x7fELF\x02\x01\x01\x00\x00\x00\x00\x00".to_vec(), b"PK\x03\x04 a zip".to_vec(), b"\x7fELF".to_vec()]
    {
        fs::write(&program, not).unwrap();
        assert!(check(&program, running, &source(), "0.2.0").is_err());
    }
    fs::remove_file(&program).unwrap();
    assert!(recheck(&program, running, &source()).is_err());
}

#[test]
fn a_copy_in_a_folder_of_its_own_can_replace_itself() {
    let home = folder("held");
    let app = home.join("Ore.AppImage");
    assert!(why_held(&app, &source()).is_some_and(|why| why.contains("isn’t a file")));
    fs::write(&app, appimage_bytes(b"")).unwrap();
    assert_eq!(why_held(&app, &source()), None);
    assert_eq!(why_fixed(&app), None);
}

/// An AppImage in a folder of the test's own that, opened, writes `opened` beside itself.
fn opening(name: &str) -> (PathBuf, PathBuf) {
    let home = folder(name);
    let (opened, app) = (home.join("opened"), home.join("Ore.AppImage"));
    fs::write(&app, format!("#!/bin/sh\necho opened >> '{}'\n", opened.display())).unwrap();
    fs::set_permissions(&app, fs::Permissions::from_mode(0o755)).unwrap();
    (app, opened)
}

/// The shell [`reopen`] starts, waiting for `pid` to open `app`.
fn reopening(pid: u32, app: &Path) -> std::process::Child {
    Command::new("/bin/sh").args(["-c", REOPEN, "ore-reopen"]).arg(pid.to_string()).arg(app).spawn().unwrap()
}

#[test]
fn the_appimage_opens_once_the_old_ore_has_gone() {
    let (app, opened) = opening("reopen");
    // The old Ore: a process that goes a moment after the shell starts waiting for it.
    let mut old = Command::new("sleep").arg("0.6").spawn().unwrap();
    let mut shell = reopening(old.id(), &app);
    std::thread::sleep(std::time::Duration::from_millis(250));
    assert!(!opened.exists(), "the AppImage opened while the old Ore ran");
    assert!(shell.wait().unwrap().success());
    assert_eq!(fs::read_to_string(&opened).unwrap(), "opened\n");
    old.wait().unwrap();
}

#[test]
fn an_old_ore_its_parent_hasnt_reaped_is_gone() {
    let (app, opened) = opening("zombie");
    // Ended and not waited for: a zombie, still in /proc.
    let mut old = Command::new("true").spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    let mut shell = reopening(old.id(), &app);
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(shell.wait().unwrap().success()));
    // Well before the ten seconds it would wait for an Ore still running.
    assert_eq!(finished.recv_timeout(std::time::Duration::from_secs(2)), Ok(true), "it waited for a zombie");
    assert_eq!(fs::read_to_string(&opened).unwrap(), "opened\n");
    old.wait().unwrap();
}
