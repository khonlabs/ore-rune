use std::io::Write as _;

use tempfile::TempDir;

use super::*;

/// Writes `data` as a copy named `name` in `folder`: where it is.
fn copy(folder: &Path, name: &str, data: &[u8]) -> PathBuf {
    let out = Out::Copy { folder: folder.to_owned(), name: name.to_owned() };
    out.write(|to| to.write_all(data).map(|()| true)).unwrap().expect("something to write")
}

/// The names in `folder`, in order.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

fn is_readonly(path: &Path) -> bool {
    fs::metadata(path).unwrap().permissions().readonly()
}

/// The person chose `path` in the Save dialog.
fn chosen(path: &Path) -> Destination {
    Destination::Chosen { path: path.to_owned(), extension: None }
}

/// `data` written out, on its way elsewhere.
fn passing(root: &Path, data: &[u8]) -> PathBuf {
    let from = root.join("Saving/0");
    Out::Passing(from.clone()).write(|to| to.write_all(data).map(|()| true)).unwrap().expect("something to write")
}

#[test]
fn a_copy_cant_be_written_to_so_that_an_app_asks_where_to_keep_what_is_changed_in_it() {
    let root = TempDir::new().unwrap();
    let folder = root.path().join("Opened/7-2");
    let copy = copy(&folder, "Plan.docx", b"the plan");
    assert_eq!(copy, folder.join("Plan.docx"));
    assert_eq!(fs::read(&copy).unwrap(), b"the plan");
    assert!(is_readonly(&copy));
}

#[test]
fn a_copy_there_already_is_the_one_that_opens() {
    let root = TempDir::new().unwrap();
    let first = copy(root.path(), "Plan.docx", b"the plan");
    let written = fs::metadata(&first).unwrap().modified().unwrap();
    assert_eq!(copy(root.path(), "Plan.docx", b"the plan"), first);
    assert_eq!(fs::metadata(&first).unwrap().modified().unwrap(), written, "it wasn't written again");
    assert_eq!(names(root.path()), ["Plan.docx"]);
}

#[test]
fn a_copy_that_says_something_else_stays_and_the_new_one_goes_beside_it() {
    let root = TempDir::new().unwrap();
    let mine = root.path().join("Plan.docx");
    // An app that writes to it all the same, or an earlier Ore's copy, which could be.
    fs::write(&mine, b"the plan, with my notes").unwrap();
    assert_eq!(copy(root.path(), "Plan.docx", b"the plan"), root.path().join("Plan (2).docx"));
    assert_eq!(copy(root.path(), "Plan.docx", b"the plan"), root.path().join("Plan (2).docx"), "once");
    // As long, and different.
    assert_eq!(copy(root.path(), "Plan.docx", b"the plam"), root.path().join("Plan (3).docx"));
    assert_eq!(fs::read(&mine).unwrap(), b"the plan, with my notes");
}

#[test]
fn a_large_copy_is_compared_to_its_end() {
    let root = TempDir::new().unwrap();
    let mut data = vec![7; 100_000];
    copy(root.path(), "a.bin", &data);
    data[99_999] = 8;
    copy(root.path(), "a.bin", &data);
    assert_eq!(names(root.path()), ["a (2).bin", "a.bin"]);
}

#[test]
fn what_isnt_written_whole_isnt_written_at_all() {
    let root = TempDir::new().unwrap();
    let outs = [
        Out::Copy { folder: root.path().join("Opened"), name: "Plan.pdf".into() },
        Out::Passing(root.path().join("Saving/0")),
    ];
    for out in outs {
        let half = out.write(|to| {
            to.write_all(b"half")?;
            Err(io::Error::other("the disk went away"))
        });
        assert!(half.is_err());
        assert_eq!(out.write(|_| Ok(false)).unwrap(), None, "nothing to write");
    }
    assert_eq!((names(&root.path().join("Opened")), names(&root.path().join("Saving"))), (vec![], vec![]));
}

#[test]
fn a_saved_file_replaces_what_the_person_agreed_to() {
    let root = TempDir::new().unwrap();
    let from = passing(root.path(), b"%PDF new");
    let to = root.path().join("Plan.pdf");
    fs::write(&to, b"%PDF old").unwrap();
    place(&from, &chosen(&to)).unwrap();
    assert_eq!(fs::read(&to).unwrap(), b"%PDF new");
    assert!(!is_readonly(&to), "it is the person's");
    assert!(!from.exists());
    assert_eq!(names(root.path()), ["Plan.pdf", "Saving"], "and nothing else is left");
}

#[cfg(unix)]
#[test]
fn a_save_over_a_link_writes_the_file_it_leads_to() {
    let root = TempDir::new().unwrap();
    let synced = root.path().join("Synced");
    fs::create_dir(&synced).unwrap();
    let (real, link) = (synced.join("Real.pdf"), root.path().join("Plan.pdf"));
    fs::write(&real, b"%PDF old").unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    place(&passing(root.path(), b"%PDF new"), &chosen(&link)).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink(), "the link is still one");
    assert_eq!(fs::read(&real).unwrap(), b"%PDF new");

    // One that leads nowhere is all there is to write.
    fs::remove_file(&real).unwrap();
    place(&passing(root.path(), b"%PDF newer"), &chosen(&link)).unwrap();
    assert_eq!(fs::read(&link).unwrap(), b"%PDF newer");
}

#[cfg(unix)]
#[test]
fn a_saved_file_has_the_permissions_any_new_file_has() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = TempDir::new().unwrap();
    let (saved, made) = (root.path().join("saved"), root.path().join("made"));
    place(&passing(root.path(), b"notes"), &chosen(&saved)).unwrap();
    fs::File::create(&made).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode();
    assert_eq!(mode(&saved), mode(&made));
}

#[test]
fn a_save_that_cant_be_put_there_leaves_nothing_behind() {
    let root = TempDir::new().unwrap();
    for to in [
        chosen(&root.path().join("Gone/Plan.pdf")),
        Destination::Chosen { path: root.path().join("Gone/Plan"), extension: Some("pdf".into()) },
        Destination::Folder { folder: root.path().join("Gone"), name: "Plan.pdf".into(), nth: 1 },
    ] {
        let from = passing(root.path(), b"%PDF");
        let err = place(&from, &to).unwrap_err();
        assert_eq!(why(&err), "its folder isn’t there any more");
        assert!(!from.exists(), "no one would find it");
    }
    assert_eq!(names(root.path()), ["Saving"], "and no folder is made for it");
}

#[test]
fn a_file_saved_with_others_takes_the_first_free_name() {
    let root = TempDir::new().unwrap();
    let folder = root.path().join("Trip");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("IMG.jpg"), b"mine").unwrap();
    for (nth, data) in [(1, b"first"), (2, b"other")] {
        let to = Destination::Folder { folder: folder.clone(), name: "IMG.jpg".into(), nth };
        place(&passing(root.path(), data), &to).unwrap();
    }
    assert_eq!(names(&folder), ["IMG (2).jpg", "IMG (3).jpg", "IMG.jpg"]);
    assert_eq!(fs::read(folder.join("IMG.jpg")).unwrap(), b"mine", "nothing there is replaced");
    assert_eq!(fs::read(folder.join("IMG (3).jpg")).unwrap(), b"other");
}

#[test]
fn the_extension_the_person_left_off_is_put_back() {
    let root = TempDir::new().unwrap();
    let typed = |path: &str| Destination::Chosen { path: root.path().join(path), extension: Some("pdf".into()) };
    place(&passing(root.path(), b"%PDF 1"), &typed("report")).unwrap();
    assert_eq!(names(root.path()), ["Saving", "report.pdf"]);
    // No one asked about replacing `report.pdf`.
    place(&passing(root.path(), b"%PDF 2"), &typed("report")).unwrap();
    assert_eq!(fs::read(root.path().join("report.pdf")).unwrap(), b"%PDF 1");
    assert_eq!(fs::read(root.path().join("report (2).pdf")).unwrap(), b"%PDF 2");
    // They agreed to replace the very file they typed.
    fs::write(root.path().join("notes"), b"old").unwrap();
    place(&passing(root.path(), b"%PDF 3"), &typed("notes")).unwrap();
    assert_eq!(fs::read(root.path().join("notes")).unwrap(), b"%PDF 3");
}

#[test]
fn a_disk_that_doesnt_know_how_to_flush_has_the_file_all_the_same() {
    // macOS' answer to a share it can't ask, and Linux' to a file system without the call.
    for kind in [io::ErrorKind::Unsupported, io::ErrorKind::InvalidInput] {
        assert!(cannot_be_asked(&io::Error::from(kind)), "{kind}");
    }
    assert!(!cannot_be_asked(&io::Error::from(io::ErrorKind::StorageFull)));
    assert!(!cannot_be_asked(&io::Error::other("the disk went away")));
}
