use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use ore_core::{
    Account, Attachment, Header, MailStore, MessageId, OutgoingAttachment, Prefill, Provider, Scope, ServerError,
    fixture,
};
use ore_sync::demo::DemoServer;
use rune::dirs::AppDirs;
use rune::{FileDialogKind, PathAction, Runtime, SaveFileChoice};
use tempfile::TempDir;

use super::*;
use crate::app::disk::HeldUp;
use crate::app::fake_web::FakeWeb;
use crate::app::{APP_ID, App};
use crate::testing::{SERVED, arriving, click, inbox_server, settle, told, window};

fn folders(root: &Path) -> Folders {
    Folders::of(&AppDirs::rooted(root, APP_ID))
}

/// The demo, its files written under `root`.
fn demo(root: &Path) -> App {
    App::demo(Arc::new(FakeWeb::default()), Some(folders(root)))
}

#[test]
fn several_files_are_listed_as_a_sentence_lists_them() {
    let names: Vec<String> = ["a.pdf", "b.pdf", "c.pdf", "d.pdf"].map(str::to_owned).into();
    assert_eq!(listed(&names[..1]), "“a.pdf”");
    assert_eq!(listed(&names[..2]), "“a.pdf” and “b.pdf”");
    assert_eq!(listed(&names[..3]), "“a.pdf”, “b.pdf” and “c.pdf”");
    assert_eq!(listed(&names), "“a.pdf”, “b.pdf” and 2 others");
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
    let mut app = demo(root);
    let (message, part) = with_file(&app.store, scope, name);
    app.open_scope(scope);
    app.open_message(message);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken, message, part)
}

/// The key of the tile of file `part` of `message`.
fn tile(message: MessageId, part: &str) -> String {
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
    click(&mut rt, &woken, &tile(message, &part));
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
    click(&mut rt, &woken, &tile(message, &part));
    assert!(rt.find("reader-file-check-dialog").is_some());
    assert!(opened(&mut rt).is_empty(), "nothing is written or opened while it asks");
    assert!(!folders(root.path()).opened().exists());

    click(&mut rt, &woken, "reader-file-open-anyway");
    assert!(rt.find("reader-file-check-dialog").is_none());
    let [copy] = &opened(&mut rt)[..] else { panic!("one file opens") };
    assert!(copy.ends_with("claim-formfdp.html"), "under the name its extension is judged by");
}

#[test]
fn saving_asks_where_and_puts_the_file_there() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, part) = reading_file(root.path(), Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    click(&mut rt, &woken, &format!("{}-save", tile(message, &part)));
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
    assert_eq!(fs::read_dir(folders(root.path()).saving()).unwrap().count(), 0, "nothing is left on the way");
}

#[test]
fn a_save_the_person_cancels_writes_nothing() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, part) = reading_file(root.path(), Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    click(&mut rt, &woken, &format!("{}-save", tile(message, &part)));
    rt.resolve_file_dialog(None).unwrap();
    settle(&mut rt, &woken);
    assert!(rt.state.files.transfers().is_idle());
    assert!(told(&rt).is_empty());
    assert!(!folders(root.path()).saving().exists());
}

#[test]
fn a_save_that_cant_be_put_there_says_why() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, part) = reading_file(root.path(), Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    click(&mut rt, &woken, &format!("{}-save", tile(message, &part)));
    // A folder that isn't there.
    rt.resolve_file_dialog(Some(root.path().join("Gone/notes.pdf"))).unwrap();
    settle(&mut rt, &woken);
    assert_eq!(said(&rt), ["Couldn’t save “sync-notes.pdf”: its folder isn’t there any more."]);
}

#[test]
fn a_file_opened_again_is_the_copy_its_app_may_still_have() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, part) = reading_file(root.path(), Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    click(&mut rt, &woken, &tile(message, &part));
    let [copy] = &opened(&mut rt)[..] else { panic!("one file opens") };
    assert!(fs::metadata(copy).unwrap().permissions().readonly(), "an app asks where to keep what is changed in it");
    click(&mut rt, &woken, &tile(message, &part));
    assert_eq!(opened(&mut rt), [copy.as_path()]);

    drop(rt);
    // Ore starts again, into an update say, a moment later.
    let (mut rt, woken, message, part) = reading_file(root.path(), Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    assert!(copy.exists(), "the app that shows it still has its file");
    click(&mut rt, &woken, &tile(message, &part));
    assert_eq!(opened(&mut rt), [copy.as_path()]);
}

#[test]
fn the_save_dialog_offers_the_files_kind_so_it_keeps_its_extension() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, part) = reading_file(root.path(), Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    click(&mut rt, &woken, &format!("{}-save", tile(message, &part)));
    let (_, options) = rt.file_dialog().expect("the Save dialog");
    let kinds: Vec<_> = options.filters.iter().map(|(name, own)| (name.as_str(), own[0].as_str())).collect();
    assert_eq!(kinds, [("PDF", "pdf"), ("All Files", "*")]);
    // A dialog that leaves the name as typed, as Linux' does.
    let typed = SaveFileChoice { path: root.path().join("notes"), filter_index: Some(0) };
    rt.resolve_save_file_dialog(Some(typed)).unwrap();
    settle(&mut rt, &woken);
    assert!(root.path().join("notes.pdf").exists());

    click(&mut rt, &woken, &format!("{}-save", tile(message, &part)));
    let typed = SaveFileChoice { path: root.path().join("mine"), filter_index: Some(1) };
    rt.resolve_save_file_dialog(Some(typed)).unwrap();
    settle(&mut rt, &woken);
    assert!(root.path().join("mine").exists(), "All Files takes any name");
}

/// A message its server lists with `Plan.pdf`, too large to be fetched ahead, and as it is.
fn notes() -> (Header, &'static [u8]) {
    let whole = b"Subject: Notes\r\nMIME-Version: 1.0\r\n\
        Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
        --b\r\nContent-Type: text/plain\r\n\r\nThe whole of what it says.\r\n\
        --b\r\nContent-Type: application/pdf; name=\"Plan.pdf\"\r\n\
        Content-Disposition: attachment; filename=\"Plan.pdf\"\r\n\
        Content-Transfer-Encoding: base64\r\n\r\nJVBERi0=\r\n--b--\r\n";
    let file = Attachment {
        part: "2".to_owned(),
        name: "Plan.pdf".to_owned(),
        mime_type: "application/pdf".to_owned(),
        size: 20 * 1024 * 1024,
        ..Attachment::default()
    };
    (Header { attachments: vec![file].into(), size: Some(27 * 1024 * 1024), ..arriving("notes") }, whole)
}

/// The demo in a window, its files written under `root`, beside an account `server` serves: the one
/// message there.
fn serving(root: &Path, server: &DemoServer) -> (Runtime<App>, mpsc::Receiver<()>, MessageId) {
    let account = Account::new(SERVED, Provider::Demo, "me@demo.example", "Me");
    let (mut rt, woken) = window(demo(root).served(account, server));
    settle(&mut rt, &woken);
    let store = &rt.state.store;
    let inbox = store.messages_in(Scope::AllInboxes);
    let message = *inbox.iter().find(|&&id| store.message(id).unwrap().account == SERVED).expect("it came");
    (rt, woken, message)
}

/// Opens `message` in the window, which has it from its server.
fn open(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, message: MessageId) {
    rt.update(|app, _| {
        app.open_scope(Scope::AllInboxes);
        app.open_message(message);
    });
    settle(rt, woken);
}

/// The demo in a window, its files written under `root`, beside an account `server` serves that has
/// the message [`notes`], open, and nothing of it but what its server lists: the message.
fn downloading(root: &Path, server: &DemoServer) -> (Runtime<App>, mpsc::Receiver<()>, MessageId, HeldUp) {
    let (header, whole) = notes();
    server.put_whole(header, whole);
    let (mut rt, woken, message) = serving(root, server);
    // The disk is asked for the message, then for what the test presses, before the server has given
    // either.
    let mut held = None;
    rt.update(|app, _| {
        held = Some(app.disk.hold_up());
        app.open_scope(Scope::AllInboxes);
        app.open_message(message);
    });
    rt.frame(1.0 / 60.0);
    (rt, woken, message, held.expect("the disk is held up"))
}

fn said(rt: &Runtime<App>) -> Vec<String> {
    told(rt).into_iter().map(|(_, said)| said).collect()
}

/// Runs frames until `rt` shows `tile`, saying `says`.
fn until(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, tile: &str, says: &str) {
    let shown = |rt: &Runtime<App>| {
        rt.elements().into_iter().any(|e| e.key.as_deref() == Some(tile) && e.label.as_deref() == Some(says))
    };
    while !shown(rt) {
        woken.recv_timeout(std::time::Duration::from_secs(10)).expect("finished work wakes the window");
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn a_file_waited_for_opens_from_the_message_its_server_says_anew_meanwhile() {
    let root = TempDir::new().unwrap();
    let server = inbox_server();
    let (header, whole) = notes();
    server.put_whole(header.clone(), whole);
    let hold = server.hold(header.reference.clone());
    let (mut rt, woken, before) = serving(root.path(), &server);
    rt.update(|app, _| {
        app.open_scope(Scope::AllInboxes);
        app.open_message(before);
    });
    until(&mut rt, &woken, &tile(before, "2"), "Open Plan.pdf, 21 MB");
    rt.click(&tile(before, "2"));
    until(&mut rt, &woken, &tile(before, "2"), "Opening Plan.pdf");

    server.put_whole(Header { subject: "Said anew".to_owned(), ..header.clone() }, whole);
    rt.update(|app, _| assert!(app.get_mail()));
    let now = loop {
        let now = rt.state.store.message_named(SERVED, &header.reference).unwrap();
        if now != before {
            break now;
        }
        woken.recv_timeout(std::time::Duration::from_secs(10)).expect("finished work wakes the window");
        rt.frame(1.0 / 60.0);
    };
    assert_eq!(rt.state.file_state(now, "2"), FileState::Opening, "the same file to the person");
    drop(hold);
    settle(&mut rt, &woken);
    let [copy] = &opened(&mut rt)[..] else { panic!("it opens: {:?}", said(&rt)) };
    assert_eq!(fs::read(copy).unwrap(), b"%PDF-");
    assert!(said(&rt).is_empty());
}

#[test]
fn a_file_pressed_while_its_message_downloads_opens_once_it_is_here() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, held) = downloading(root.path(), &inbox_server());
    let tile = tile(message, "2");
    assert!(rt.find(&tile).is_some(), "its file shows while the message downloads");
    rt.click(&tile);
    rt.update(|app, _| app.disk.let_go(held));
    until(&mut rt, &woken, &tile, "Opening Plan.pdf");
    assert_eq!(rt.state.file_state(message, "2"), FileState::Opening);
    settle(&mut rt, &woken);
    let [copy] = &opened(&mut rt)[..] else { panic!("it opens: {:?}", said(&rt)) };
    assert_eq!(fs::read(copy).unwrap(), b"%PDF-");
    assert!(said(&rt).is_empty());
    assert_eq!(rt.state.file_state(message, "2"), FileState::Idle);
}

#[test]
fn a_file_saved_while_its_message_downloads_is_where_the_person_chose_once_it_is_here() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, held) = downloading(root.path(), &inbox_server());
    rt.click(&format!("{}-save", tile(message, "2")));
    rt.frame(1.0 / 60.0);
    let to = root.path().join("Plan.pdf");
    rt.resolve_file_dialog(Some(to.clone())).unwrap();
    rt.frame(1.0 / 60.0);
    rt.update(|app, _| app.disk.let_go(held));
    settle(&mut rt, &woken);
    assert_eq!(fs::read(to).unwrap(), b"%PDF-");
    assert!(said(&rt).is_empty());
}

#[test]
fn a_file_its_server_cant_give_says_the_servers_reason() {
    let root = TempDir::new().unwrap();
    let server = inbox_server();
    let (mut rt, woken, message, held) = downloading(root.path(), &server);
    server.fail_with(Some(ServerError::Unavailable("The server can’t be reached.".to_owned())));
    rt.click(&tile(message, "2"));
    rt.update(|app, _| app.disk.let_go(held));
    settle(&mut rt, &woken);
    assert!(opened(&mut rt).is_empty());
    assert_eq!(said(&rt), ["Couldn’t open “Plan.pdf”. The server can’t be reached."]);
    assert_eq!(rt.state.file_state(message, "2"), FileState::Idle);
}

#[test]
fn a_file_that_comes_once_the_person_has_gone_on_is_offered_to_them() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, held) = downloading(root.path(), &inbox_server());
    rt.click(&tile(message, "2"));
    rt.update(|app, _| {
        app.open_scope(Scope::Mailbox(fixture::RELEASE));
        app.disk.let_go(held);
    });
    settle(&mut rt, &woken);
    assert!(opened(&mut rt).is_empty(), "nothing comes up over what they are doing now");
    let [(id, said)] = &told(&rt)[..] else { panic!("one notice: {:?}", told(&rt)) };
    assert_eq!(said, "“Plan.pdf” is ready");
    click(&mut rt, &woken, &format!("notice-{id}-open"));
    let [copy] = &opened(&mut rt)[..] else { panic!("one file opens") };
    assert_eq!(fs::read(copy).unwrap(), b"%PDF-");
    assert!(told(&rt).is_empty(), "and the notice is done with");
}

#[test]
fn a_file_on_its_way_from_an_account_removed_ends_with_it() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, held) = downloading(root.path(), &inbox_server());
    rt.click(&tile(message, "2"));
    rt.update(|app, _| app.disk.let_go(held));
    until(&mut rt, &woken, &tile(message, "2"), "Opening Plan.pdf");
    rt.update(|app, tx| app.remove_account(SERVED, ore_feature_settings::Removal::Here, tx.clock()));
    settle(&mut rt, &woken);
    assert!(opened(&mut rt).is_empty());
    assert_eq!(said(&rt), ["Couldn’t open “Plan.pdf”. Its account was removed."]);
}

/// Has the window save every file of `message`, which is open, in `folder`.
fn save_files(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, message: MessageId, folder: &Path) {
    click(rt, woken, &format!("reader-files-{}-save", message.0));
    let (kind, options) = rt.file_dialog().expect("the folder dialog");
    assert_eq!((kind, options.title.as_str()), (FileDialogKind::Folder, "Save Attachments"));
    rt.resolve_file_dialog(Some(folder.to_owned())).unwrap();
    settle(rt, woken);
}

#[test]
fn saving_every_file_puts_each_in_the_folder_chosen_and_replaces_none_there() {
    let root = TempDir::new().unwrap();
    let server = inbox_server();
    // Two photographs of one name, as phones send them.
    let whole = b"Subject: Trip\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
        --b\r\nContent-Type: text/plain\r\n\r\nHere they are.\r\n\
        --b\r\nContent-Type: image/jpeg; name=\"IMG.jpg\"\r\nContent-Disposition: attachment\r\n\r\nfirst\r\n\
        --b\r\nContent-Type: image/jpeg; name=\"IMG.jpg\"\r\nContent-Disposition: attachment\r\n\r\nsecond\r\n\
        --b\r\nContent-Type: text/csv; name=\"costs.csv\"\r\nContent-Disposition: attachment\r\n\r\n1,2\r\n--b--\r\n";
    server.put_whole(arriving("trip"), &whole[..]);
    let (mut rt, woken, message) = serving(root.path(), &server);
    open(&mut rt, &woken, message);
    let folder = root.path().join("Trip");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("IMG.jpg"), b"mine").unwrap();

    save_files(&mut rt, &woken, message, &folder);
    assert!(said(&rt).is_empty(), "{:?}", said(&rt));
    let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap();
    assert_eq!((read("IMG.jpg").as_str(), read("costs.csv").as_str()), ("mine", "1,2"));
    let photos: std::collections::BTreeSet<String> = [read("IMG (2).jpg"), read("IMG (3).jpg")].into();
    assert_eq!(photos, ["first".to_owned(), "second".to_owned()].into());

    save_files(&mut rt, &woken, message, &root.path().join("Gone"));
    let why = "its folder isn’t there any more";
    assert_eq!(said(&rt), [format!("Couldn’t save “IMG.jpg”, “IMG.jpg” and “costs.csv”: {why}.")]);
}

#[test]
fn a_picture_the_page_shows_opens_and_saves_as_a_file_does() {
    /// A picture of one pixel.
    const PNG: &str =
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let root = TempDir::new().unwrap();
    let server = inbox_server();
    let whole = format!(
        "Subject: Trip\r\nMIME-Version: 1.0\r\n\
        Content-Type: multipart/related; boundary=\"b\"\r\n\r\n\
        --b\r\nContent-Type: text/html\r\n\r\n\
        <p>Look: <img src=\"cid:Photo@Phone\" width=\"300\" height=\"200\"></p>\r\n\
        --b\r\nContent-Type: image/png; name=\"IMG_1.png\"\r\nContent-ID: <Photo@Phone>\r\n\
        Content-Disposition: inline; filename=\"IMG_1.png\"\r\n\
        Content-Transfer-Encoding: base64\r\n\r\n{PNG}\r\n--b--\r\n"
    );
    server.put_whole(arriving("trip"), whole.into_bytes());
    let (mut rt, woken, message) = serving(root.path(), &server);
    open(&mut rt, &woken, message);
    assert_eq!(rt.state.store.message(message).unwrap().files().count(), 0, "it is no file of the message");

    let picture = format!("reader-picture-{}-0", message.0);
    secondary_click(&mut rt, &woken, &picture);
    click(&mut rt, &woken, "reader-menu-open-picture");
    let [copy] = &opened(&mut rt)[..] else { panic!("the picture opens: {:?}", said(&rt)) };
    assert!(copy.ends_with("IMG_1.png"), "{}", copy.display());
    let bytes = fs::read(copy).unwrap();
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

    secondary_click(&mut rt, &woken, &picture);
    click(&mut rt, &woken, "reader-menu-save-picture");
    let to = root.path().join("Kept.png");
    rt.resolve_file_dialog(Some(to.clone())).unwrap();
    settle(&mut rt, &woken);
    assert_eq!(fs::read(to).unwrap(), bytes);
    assert!(said(&rt).is_empty());
}

/// Opens the context menu of what `key` names.
fn secondary_click(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, key: &str) {
    let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("{key} isn’t shown"));
    rt.secondary_down(x + w / 2.0, y + h / 2.0);
    rt.secondary_up(x + w / 2.0, y + h / 2.0);
    settle(rt, woken);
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
    click(&mut rt, &woken, &tile(message, &part));
    assert_eq!(said(&rt), ["Couldn’t open “sync-notes.pdf”: Ore found no folder of yours to write it to."]);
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
    assert!(html.contains("sync-notes.pdf, "), "and the files it carries");
    assert!(told(&rt).is_empty());
}

/// Has the window print `message`, held up on the disk until it is asked for.
fn print(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, message: MessageId, held: HeldUp) {
    rt.click(&format!("reader-message-{}-more", message.0));
    rt.frame(1.0 / 60.0);
    rt.click("reader-menu-print");
    rt.update(|app, _| app.disk.let_go(held));
    settle(rt, woken);
}

#[test]
fn printing_a_message_not_downloaded_yet_prints_what_it_says() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, message, held) = downloading(root.path(), &inbox_server());
    print(&mut rt, &woken, message, held);
    let [page] = &opened(&mut rt)[..] else { panic!("one page opens: {:?}", said(&rt)) };
    let html = fs::read_to_string(page).unwrap();
    assert!(html.contains("The whole of what it says."), "{html}");
    assert!(html.contains("Plan.pdf, 5 bytes"), "its files as the message has them: {html}");
}

#[test]
fn printing_a_message_its_server_cant_give_says_so_rather_than_print_a_line_of_it() {
    let root = TempDir::new().unwrap();
    let server = inbox_server();
    let (mut rt, woken, message, held) = downloading(root.path(), &server);
    server.fail_with(Some(ServerError::Unavailable("The server can’t be reached.".to_owned())));
    print(&mut rt, &woken, message, held);
    assert!(opened(&mut rt).is_empty());
    assert_eq!(said(&rt), ["Couldn’t print “About notes”. The server can’t be reached."]);
}
