use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use ore_core::{MailStore, MessageId, OutgoingAttachment, Prefill, Scope, fixture};
use rune::dirs::AppDirs;
use rune::{FileDialogKind, PathAction, Runtime};
use tempfile::TempDir;

use super::*;
use crate::app::fake_web::FakeWeb;
use crate::app::{APP_ID, App};
use crate::testing::{click, settle, told, window};

fn folders(root: &Path) -> Folders {
    Folders::of(&AppDirs::rooted(root, APP_ID))
}

fn file(message: u64, part: &str) -> FileRef {
    FileRef::new(MessageId(message), part)
}

/// The id of the transfer `effect` starts, and where it has the disk write.
fn started(effect: Effect) -> (TransferId, PathBuf) {
    let Effect::Write { id, to, .. } = effect else { panic!("a transfer starts: {effect:?}") };
    (id, to)
}

#[test]
fn an_opened_file_is_written_into_a_folder_of_its_own_then_opens() {
    let root = TempDir::new().unwrap();
    let mut transfers = Transfers::new(Some(folders(root.path())));
    let (id, copy) = started(transfers.step(Event::Open { file: file(7, "2"), name: "Plan.pdf".into() }));
    assert!(copy.ends_with("Files/Opened/7-2/Plan.pdf"), "{}", copy.display());
    assert!(!transfers.is_idle());
    assert_eq!(
        transfers.step(Event::Open { file: file(7, "2"), name: "Plan.pdf".into() }),
        Effect::None,
        "a file opening opens once"
    );

    assert_eq!(transfers.step(Event::Written(id, Ok(true))), Effect::Open { path: copy, name: "Plan.pdf".into() });
    assert!(transfers.is_idle());
    assert!(matches!(
        transfers.step(Event::Open { file: file(7, "2"), name: "Plan.pdf".into() }),
        Effect::Write { .. }
    ));
}

#[test]
fn a_part_named_as_a_path_stays_in_its_folder() {
    let root = TempDir::new().unwrap();
    let mut transfers = Transfers::new(Some(folders(root.path())));
    let (_, copy) = started(transfers.step(Event::Open { file: file(7, "../../x"), name: "a.txt".into() }));
    assert!(copy.ends_with("Files/Opened/7-..-..-x/a.txt"), "{}", copy.display());
}

#[test]
fn a_saved_file_is_written_then_moved_where_the_person_chose() {
    let root = TempDir::new().unwrap();
    let mut transfers = Transfers::new(Some(folders(root.path())));
    let to = root.path().join("Desktop/Plan.pdf");
    let (id, written) =
        started(transfers.step(Event::Save { file: file(7, "2"), name: "Plan.pdf".into(), to: to.clone() }));
    assert_eq!(written, folders(root.path()).saving.join("0"));
    assert_eq!(transfers.state(MessageId(7), "2"), FileState::Saving);
    assert_eq!(transfers.state(MessageId(7), "3"), FileState::Idle);
    // Saved twice, to two places, it is two saves.
    let (second, _) =
        started(transfers.step(Event::Save { file: file(7, "2"), name: "Plan.pdf".into(), to: to.clone() }));
    assert_eq!(transfers.saving(), 2);

    assert_eq!(transfers.step(Event::Written(id, Ok(true))), Effect::Move { id, from: written, to });
    assert_eq!(transfers.state(MessageId(7), "2"), FileState::Saving, "until it is there");
    assert_eq!(transfers.step(Event::Moved(id, Ok(()))), Effect::None);
    assert_eq!(
        transfers.step(Event::Written(second, Err("disk full".into()))),
        Effect::Tell("Couldn’t save “Plan.pdf”: disk full.".into())
    );
    assert!(transfers.is_idle());
}

#[test]
fn what_goes_wrong_is_said_for_the_file_it_happened_to() {
    let root = TempDir::new().unwrap();
    let mut transfers = Transfers::new(Some(folders(root.path())));
    let (id, _) = started(transfers.step(Event::Open { file: file(7, "2"), name: "Plan.pdf".into() }));
    assert_eq!(
        transfers.step(Event::Written(id, Ok(false))),
        Effect::Tell("Couldn’t open “Plan.pdf”: it isn’t on this computer.".into())
    );
    let to = root.path().join("Plan.pdf");
    let (id, _) = started(transfers.step(Event::Save { file: file(7, "2"), name: "Plan.pdf".into(), to }));
    transfers.step(Event::Written(id, Ok(true)));
    assert_eq!(
        transfers.step(Event::Moved(id, Err("the share went away".into()))),
        Effect::Tell("Couldn’t save “Plan.pdf”: the share went away.".into())
    );
    assert!(transfers.is_idle());
    assert_eq!(transfers.step(Event::Moved(id, Ok(()))), Effect::None, "a transfer ends once");
    assert_eq!(transfers.step(Event::Written(TransferId(99), Ok(true))), Effect::None);
}

#[test]
fn a_file_attached_to_a_message_being_written_opens_from_a_copy_of_what_it_holds() {
    let root = TempDir::new().unwrap();
    let mut transfers = Transfers::new(Some(folders(root.path())));
    let data: Arc<[u8]> = Arc::from(&b"%PDF"[..]);
    let shown = transfers.step(Event::Show { name: "Plan/2.pdf".into(), data: data.clone() });
    let Effect::Put { id, data: put, to: copy } = shown else { panic!("{shown:?}") };
    assert_eq!(put, data);
    assert!(copy.starts_with(folders(root.path()).opened), "{}", copy.display());
    let name = copy.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(transfers.step(Event::Moved(id, Ok(()))), Effect::Open { path: copy, name });
    assert!(transfers.is_idle());

    let again = transfers.step(Event::Show { name: "Plan.pdf".into(), data });
    let Effect::Put { id, .. } = again else { panic!("{again:?}") };
    let failed = transfers.step(Event::Moved(id, Err("disk full".into())));
    assert_eq!(failed, Effect::Tell("Couldn’t open “Plan.pdf”: disk full.".into()));
}

#[test]
fn without_a_folder_of_the_persons_nothing_is_written() {
    let mut transfers = Transfers::new(None);
    assert_eq!(
        transfers.step(Event::Open { file: file(7, "2"), name: "Plan.pdf".into() }),
        Effect::Tell("Couldn’t open “Plan.pdf”: Ore found no folder of yours to write it to.".into())
    );
    let to = PathBuf::from("Plan.pdf");
    assert!(matches!(transfers.step(Event::Save { file: file(7, "2"), name: "Plan.pdf".into(), to }), Effect::Tell(_)));
    assert!(transfers.is_idle());
}

#[test]
fn a_file_is_written_whole_or_not_at_all() {
    let folder = TempDir::new().unwrap();
    let to = folder.path().join("in/a/folder/notes.txt");
    assert!(write_whole(&to, |out| io::Write::write_all(out, b"first").map(|()| true)).unwrap());
    assert_eq!(fs::read(&to).unwrap(), b"first");

    assert!(write_whole(&to, |out| io::Write::write_all(out, b"second").map(|()| true)).unwrap());
    assert_eq!(fs::read(&to).unwrap(), b"second", "a copy there is replaced");
    let failed = write_whole(&to, |out| {
        io::Write::write_all(out, b"half")?;
        Err(io::Error::other("disk full"))
    });
    assert!(failed.is_err());
    assert!(!write_whole(&to, |_| Ok(false)).unwrap(), "nothing to write");
    assert_eq!(fs::read(&to).unwrap(), b"second", "what was there stays");
    assert_eq!(fs::read_dir(to.parent().unwrap()).unwrap().count(), 1, "and nothing else is left");
}

#[cfg(unix)]
#[test]
fn a_written_file_has_the_permissions_any_new_file_has() {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = TempDir::new().unwrap();
    let (written, made) = (folder.path().join("written"), folder.path().join("made"));
    write_whole(&written, |_| Ok(true)).unwrap();
    fs::File::create(&made).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode();
    assert_eq!(mode(&written), mode(&made));
}

#[test]
fn a_saved_file_moves_over_what_is_there() {
    let folder = TempDir::new().unwrap();
    let (from, to) = (folder.path().join("0"), folder.path().join("Plan.pdf"));
    fs::write(&from, b"%PDF new").unwrap();
    fs::write(&to, b"%PDF old").unwrap();
    write::move_whole(&from, &to).unwrap();
    assert_eq!(fs::read(&to).unwrap(), b"%PDF new");
    assert!(!from.exists());
    assert!(write::move_whole(&from, &to).is_err(), "nothing left to move");
}

#[test]
fn emptying_takes_the_folders_and_minds_none_that_are_gone() {
    let folder = TempDir::new().unwrap();
    let opened = folder.path().join("Opened");
    fs::create_dir_all(opened.join("7-2")).unwrap();
    fs::write(opened.join("7-2/Plan.pdf"), b"%PDF").unwrap();
    empty(&[opened.clone(), folder.path().join("Saving")]);
    assert!(!opened.exists());
    assert!(folder.path().exists());
}

/// The message in `scope` with the file `name`, and the file's part.
fn with_file(store: &MailStore, scope: Scope, name: &str) -> (MessageId, String) {
    store
        .messages_in(scope)
        .iter()
        .find_map(|&id| {
            let file = store.message(id)?.attachments.listed().iter().find(|file| file.name == name)?;
            Some((id, file.part.clone()))
        })
        .expect("the demo has the file")
}

/// The demo in a window, its files written under `root`, with the message in `scope` that has
/// the file `name` open: the message and the file's part.
fn reading_file(root: &Path, scope: Scope, name: &str) -> (Runtime<App>, mpsc::Receiver<()>, MessageId, String) {
    let mut app = App::demo(Arc::new(FakeWeb::default()), Some(folders(root)));
    let (message, part) = with_file(&app.store, scope, name);
    app.open_scope(scope);
    app.open_message(message);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken, message, part)
}

fn chip(message: MessageId, part: &str) -> String {
    format!("reader-file-{}-{part}", message.0)
}

/// The paths the window asked the system to open.
fn opened(rt: &mut Runtime<App>) -> Vec<PathBuf> {
    rt.take_path_requests()
        .into_iter()
        .inspect(|request| assert_eq!(request.action, PathAction::Open))
        .map(|request| request.path)
        .collect()
}

#[test]
fn pressing_a_file_opens_a_copy_written_out_of_the_mail() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, part) = reading_file(root.path(), Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    click(&mut rt, &woken, &chip(message, &part));
    let [copy] = &opened(&mut rt)[..] else { panic!("one file opens") };
    assert!(copy.ends_with(format!("Opened/{}-{part}/sync-notes.pdf", message.0)), "{}", copy.display());
    let bytes = fs::read(copy).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    assert_eq!(bytes.len() as u64, rt.state.store.attachment(message, &part).unwrap().size);
    assert!(told(&rt).is_empty());
}

#[test]
fn pressing_a_file_attached_to_a_message_being_written_opens_it() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken) = window(App::demo(Arc::new(FakeWeb::default()), Some(folders(root.path()))));
    let plan = OutgoingAttachment::read("Plan.pdf".into(), b"%PDF-1.7"[..].into());
    rt.update(|app, _| assert!(ore_feature_composer::open_with_files(app, &Prefill::default(), vec![plan])));
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "composer-1-file-0");
    let [copy] = &opened(&mut rt)[..] else { panic!("one file opens") };
    assert!(copy.ends_with("Plan.pdf"), "{}", copy.display());
    assert_eq!(fs::read(copy).unwrap(), b"%PDF-1.7");
    assert!(told(&rt).is_empty());
}

#[test]
fn a_file_that_isnt_what_its_sender_says_opens_only_once_the_person_says_so() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, part) =
        reading_file(root.path(), Scope::Mailbox(fixture::WORK_SPAM), "claim-formfdp.html");
    click(&mut rt, &woken, &chip(message, &part));
    assert!(rt.find("reader-file-check-dialog").is_some());
    assert!(opened(&mut rt).is_empty(), "nothing is written or opened while it asks");
    assert!(!folders(root.path()).opened.exists());

    click(&mut rt, &woken, "reader-file-open-anyway");
    assert!(rt.find("reader-file-check-dialog").is_none());
    let [copy] = &opened(&mut rt)[..] else { panic!("one file opens") };
    assert!(copy.ends_with("claim-formfdp.html"), "under the name its extension is judged by");
}

#[test]
fn saving_asks_where_and_puts_the_file_there() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, part) = reading_file(root.path(), Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    click(&mut rt, &woken, &format!("{}-save", chip(message, &part)));
    let (kind, options) = rt.file_dialog().expect("the Save dialog");
    assert_eq!(kind, FileDialogKind::Save);
    assert_eq!(options.file_name.as_deref(), Some("sync-notes.pdf"));
    assert_eq!(options.directory.as_deref(), AppDirs::rooted(root.path(), APP_ID).downloads());

    let to = root.path().join("Desktop/notes.pdf");
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    rt.resolve_file_dialog(Some(to.clone())).unwrap();
    settle(&mut rt, &woken);
    assert!(fs::read(&to).unwrap().starts_with(b"%PDF-"));
    assert!(told(&rt).is_empty());
    assert!(opened(&mut rt).is_empty(), "saving opens nothing");
    let saving = folders(root.path()).saving;
    assert_eq!(fs::read_dir(saving).unwrap().count(), 0, "nothing is left on the way");
}

#[test]
fn a_save_the_person_cancels_writes_nothing() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, part) = reading_file(root.path(), Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    click(&mut rt, &woken, &format!("{}-save", chip(message, &part)));
    rt.resolve_file_dialog(None).unwrap();
    settle(&mut rt, &woken);
    assert!(rt.state.files.transfers().is_idle());
    assert!(told(&rt).is_empty());
    assert!(!folders(root.path()).saving.exists());
}

#[test]
fn a_save_that_cant_be_put_there_says_why() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, part) = reading_file(root.path(), Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    click(&mut rt, &woken, &format!("{}-save", chip(message, &part)));
    // A folder that isn't there.
    rt.resolve_file_dialog(Some(root.path().join("Gone/notes.pdf"))).unwrap();
    settle(&mut rt, &woken);
    let [(_, said)] = &told(&rt)[..] else { panic!("one notice: {:?}", told(&rt)) };
    assert!(said.starts_with("Couldn’t save “sync-notes.pdf”: "), "{said}");
}

#[test]
fn ore_starts_without_the_files_an_earlier_run_wrote() {
    let root = TempDir::new().unwrap();
    let stale = folders(root.path()).opened.join("3-2/old.pdf");
    fs::create_dir_all(stale.parent().unwrap()).unwrap();
    fs::write(&stale, b"%PDF").unwrap();
    // Bodies are read after the folders are emptied: once one is in, they are.
    let (_rt, _woken, _, _) = reading_file(root.path(), Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    assert!(!stale.exists());
}

#[test]
fn with_nowhere_to_write_opening_a_file_says_so() {
    let app = crate::testing::demo();
    let (message, part) = with_file(&app.store, Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    let (mut rt, woken) = window(app);
    rt.update(|app, _| {
        app.open_scope(Scope::Mailbox(fixture::RELEASE));
        app.open_message(message);
    });
    settle(&mut rt, &woken);
    click(&mut rt, &woken, &chip(message, &part));
    let [(_, said)] = &told(&rt)[..] else { panic!("one notice: {:?}", told(&rt)) };
    assert_eq!(said, "Couldn’t open “sync-notes.pdf”: Ore found no folder of yours to write it to.");
    assert!(opened(&mut rt).is_empty());
}

#[test]
fn print_all_opens_a_page_of_the_whole_conversation_that_prints_itself() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, _) = reading_file(root.path(), Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    click(&mut rt, &woken, "reader-more");
    click(&mut rt, &woken, "reader-print");
    settle(&mut rt, &woken);
    let [page] = &opened(&mut rt)[..] else { panic!("one page opens") };
    let subject = rt.state.store.message(message).unwrap().display_subject().to_owned();
    assert!(page.ends_with(format!("{subject}.html")), "named for its subject: {}", page.display());
    assert!(page.parent().unwrap().parent().unwrap().ends_with("Opened"), "among the opened files");
    let html = fs::read_to_string(page).unwrap();
    assert!(html.contains("Content-Security-Policy"), "it guards itself");
    assert!(html.contains("print()"), "and asks to print");
    for id in rt.state.store.conversation(message) {
        let from = rt.state.store.message(id).unwrap().from.email.clone();
        assert!(html.contains(&from), "every message of it: {from}");
    }
    assert!(told(&rt).is_empty());
}
