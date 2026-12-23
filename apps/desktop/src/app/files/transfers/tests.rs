use rune::dirs::AppDirs;
use tempfile::TempDir;

use super::*;
use crate::app::APP_ID;

/// The transfers of a person whose files are under `root`.
fn transfers(root: &TempDir) -> Transfers {
    Transfers::new(Some(Folders::of(&AppDirs::rooted(root.path(), APP_ID))))
}

fn file(message: u64, part: &str) -> FileRef {
    FileRef::new(MessageId(message), part)
}

fn open(message: u64, part: &str, name: &str) -> Event {
    Event::Open { file: file(message, part), name: name.into() }
}

fn chosen(path: &str) -> Destination {
    Destination::Chosen { path: path.into(), extension: None }
}

fn save(message: u64, part: &str, name: &str) -> Event {
    Event::Save { file: file(message, part), name: name.into(), to: chosen("/home/ann/Plan.pdf") }
}

/// The one thing asked.
fn only(effects: Vec<Effect>) -> Effect {
    let [effect] = <[Effect; 1]>::try_from(effects).unwrap_or_else(|effects| panic!("one thing: {effects:?}"));
    effect
}

/// The transfer that asks the disk for a file, and where it is to be written.
fn started(effects: Vec<Effect>) -> (TransferId, Out) {
    let Effect::Write { id, out, .. } = only(effects) else { panic!("a transfer starts") };
    (id, out)
}

/// Where the disk writes what goes to `out`.
fn path(out: &Out) -> PathBuf {
    match out {
        Out::Copy { folder, name } => folder.join(name),
        Out::Passing(to) => to.clone(),
    }
}

/// The disk wrote transfer `id`'s file to `out`.
fn at(id: TransferId, out: &Out) -> Event {
    Event::Written(id, Ok(Written::At(path(out))))
}

/// The disk hasn't what transfer `id` is made of: `messages` hold it.
fn without(id: TransferId, messages: &[u64]) -> Event {
    Event::Written(id, Ok(Written::Without(messages.iter().copied().map(MessageId).collect())))
}

fn came(message: u64) -> Event {
    Event::Fetched { message: MessageId(message), came: Ok(()) }
}

fn failed(message: u64, why: &str) -> Event {
    Event::Fetched { message: MessageId(message), came: Err(why.into()) }
}

fn told(effects: Vec<Effect>) -> String {
    let Effect::Tell(said) = only(effects) else { panic!("the person is told") };
    said
}

const UNREACHED: &str = "The server can’t be reached.";

#[test]
fn an_opened_file_is_written_into_a_folder_of_its_own_then_opens() {
    let root = TempDir::new().unwrap();
    let mut transfers = transfers(&root);
    let (id, copy) = started(transfers.step(open(7, "2", "Plan.pdf")));
    assert!(path(&copy).ends_with("Files/Opened/7-2/Plan.pdf"), "{copy:?}");
    assert!(!transfers.is_idle());
    assert_eq!(transfers.state(MessageId(7), "2"), FileState::Idle, "it is over in a moment");
    assert_eq!(transfers.step(open(7, "2", "Plan.pdf")), Vec::new(), "a file opening opens once");

    assert_eq!(only(transfers.step(at(id, &copy))), Effect::Open { path: path(&copy), name: "Plan.pdf".into() });
    assert!(transfers.is_idle());
    started(transfers.step(open(7, "2", "Plan.pdf")));
}

#[test]
fn a_part_named_as_a_path_stays_in_its_folder() {
    let root = TempDir::new().unwrap();
    let (_, copy) = started(transfers(&root).step(open(7, "../../x", "a.txt")));
    assert!(path(&copy).ends_with("Files/Opened/7-..-..-x/a.txt"), "{copy:?}");
}

#[test]
fn a_saved_file_is_written_then_put_where_the_person_chose() {
    let root = TempDir::new().unwrap();
    let mut transfers = transfers(&root);
    let (id, written) = started(transfers.step(save(7, "2", "Plan.pdf")));
    assert!(matches!(&written, Out::Passing(to) if to.ends_with("Files/Saving/0")), "{written:?}");
    assert_eq!(transfers.state(MessageId(7), "2"), FileState::Saving);
    assert_eq!(transfers.state(MessageId(7), "3"), FileState::Idle);
    // Saved twice, to two places, it is two saves.
    let (second, _) = started(transfers.step(save(7, "2", "Plan.pdf")));
    assert_eq!(transfers.saving().collect::<Vec<_>>(), ["Plan.pdf", "Plan.pdf"]);

    let to = chosen("/home/ann/Plan.pdf");
    assert_eq!(only(transfers.step(at(id, &written))), Effect::Place { id, from: path(&written), to });
    assert_eq!(transfers.state(MessageId(7), "2"), FileState::Saving, "until it is there");
    assert_eq!(transfers.step(Event::Placed(id, Ok(()))), Vec::new());
    assert_eq!(
        told(transfers.step(Event::Written(second, Err("disk full".into())))),
        "Couldn’t save “Plan.pdf”: disk full."
    );
    assert!(transfers.is_idle());
}

#[test]
fn a_file_whose_message_isnt_here_waits_for_it_and_shows_so() {
    let root = TempDir::new().unwrap();
    let mut transfers = transfers(&root);
    let (id, copy) = started(transfers.step(open(7, "2", "Plan.pdf")));
    assert_eq!(only(transfers.step(without(id, &[7]))), Effect::Fetch(MessageId(7)));
    assert_eq!(transfers.state(MessageId(7), "2"), FileState::Opening);
    assert_eq!(transfers.shown(), [(file(7, "2"), FileState::Opening)]);
    assert_eq!(transfers.step(open(7, "2", "Plan.pdf")), Vec::new(), "pressed again, it opens once");
    assert_eq!(transfers.step(came(8)), Vec::new(), "another message is nothing to it");

    let (again, out) = started(transfers.step(came(7)));
    assert_eq!((again, &out), (id, &copy), "the disk is asked once more");
    let late = Effect::OpenLate { path: path(&copy), name: "Plan.pdf".into(), messages: vec![MessageId(7)] };
    assert_eq!(only(transfers.step(at(id, &copy))), late);
    assert!(transfers.is_idle());
}

#[test]
fn a_file_that_cant_be_had_says_why_once() {
    let root = TempDir::new().unwrap();
    let mut transfers = transfers(&root);
    let (id, _) = started(transfers.step(save(7, "2", "Plan.pdf")));
    transfers.step(without(id, &[7]));
    assert_eq!(transfers.state(MessageId(7), "2"), FileState::Saving);
    assert_eq!(told(transfers.step(failed(7, UNREACHED))), "Couldn’t save “Plan.pdf”. The server can’t be reached.");
    assert!(transfers.is_idle());

    // The message came, without the file its server listed.
    let (id, _) = started(transfers.step(open(7, "2", "Plan.pdf")));
    transfers.step(without(id, &[7]));
    transfers.step(came(7));
    assert_eq!(told(transfers.step(without(id, &[7]))), "Couldn’t open “Plan.pdf”: its server didn’t send it.");
    assert!(transfers.is_idle());
}

#[test]
fn what_goes_wrong_is_said_for_the_file_it_happened_to() {
    let root = TempDir::new().unwrap();
    let mut transfers = transfers(&root);
    let (id, written) = started(transfers.step(save(7, "2", "Plan.pdf")));
    transfers.step(at(id, &written));
    assert_eq!(
        told(transfers.step(Event::Placed(id, Err("the share went away".into())))),
        "Couldn’t save “Plan.pdf”: the share went away."
    );
    assert!(transfers.is_idle());
    assert_eq!(transfers.step(Event::Placed(id, Ok(()))), Vec::new(), "a transfer ends once");
    assert_eq!(transfers.step(Event::Written(TransferId(99), Err("gone".into()))), Vec::new());
}

#[test]
fn without_a_folder_of_the_persons_nothing_is_written() {
    let mut transfers = Transfers::new(None);
    let why = "Ore found no folder of yours to write it to.";
    assert_eq!(told(transfers.step(open(7, "2", "Plan.pdf"))), format!("Couldn’t open “Plan.pdf”: {why}"));
    assert_eq!(told(transfers.step(save(7, "2", "Plan.pdf"))), format!("Couldn’t save “Plan.pdf”: {why}"));
    let print = Event::Print { subject: "Plans".into(), messages: vec![MessageId(7)] };
    assert_eq!(told(transfers.step(print)), format!("Couldn’t print “Plans”: {why}"));
    let data: Arc<[u8]> = Arc::from(&b"From: a"[..]);
    let source = Event::SaveHeld { name: "Plans.eml".into(), data: data.clone(), to: chosen("/Plans.eml") };
    assert_eq!(told(transfers.step(source)), format!("Couldn’t save “Plans.eml”: {why}"));
    let attached = Event::OpenHeld { name: "Plans.eml".into(), data };
    assert_eq!(told(transfers.step(attached)), format!("Couldn’t open “Plans.eml”: {why}"));
    assert!(transfers.is_idle());
}

#[test]
fn a_file_attached_to_a_message_being_written_opens_from_a_copy_of_what_it_holds() {
    let root = TempDir::new().unwrap();
    let mut transfers = transfers(&root);
    let data: Arc<[u8]> = Arc::from(&b"%PDF"[..]);
    let open = |name: &str| Event::OpenHeld { name: name.into(), data: data.clone() };
    let Effect::Put { id, data: put, out } = only(transfers.step(open("Plan.pdf"))) else {
        panic!("it is written out")
    };
    assert_eq!(put, data);
    assert_eq!(transfers.step(open("Plan.pdf")), Vec::new(), "pressed again, it opens once");
    let (copy, name) = (path(&out), "Plan.pdf".to_owned());
    assert_eq!(only(transfers.step(at(id, &out))), Effect::Open { path: copy.clone(), name });
    assert!(transfers.is_idle());

    // Opened again, it finds the copy there; another file has a folder of its own.
    let Effect::Put { id, out, .. } = only(transfers.step(open("Plan.pdf"))) else { panic!("it is written out") };
    assert_eq!(path(&out), copy);
    assert_eq!(
        told(transfers.step(Event::Written(id, Err("disk full".into())))),
        "Couldn’t open “Plan.pdf”: disk full."
    );
    let Effect::Put { out, .. } = only(transfers.step(open("Map.pdf"))) else { panic!("it is written out") };
    assert_ne!(path(&out).parent(), copy.parent());
}

#[test]
fn a_messages_source_is_written_out_then_put_where_the_person_chose() {
    let root = TempDir::new().unwrap();
    let mut transfers = transfers(&root);
    let to = chosen("/home/ann/Plans.eml");
    let source = Event::SaveHeld { name: "Plans.eml".into(), data: Arc::from(&b"From: a"[..]), to: to.clone() };
    let Effect::Put { id, out, .. } = only(transfers.step(source)) else { panic!("it is written out") };
    assert!(transfers.saves_wait_for_threads() && !transfers.saves_wait_for_disk(), "the disk has no part in it");
    assert_eq!(only(transfers.step(at(id, &out))), Effect::Place { id, from: path(&out), to });
    assert!(transfers.saves_wait_for_threads());
    assert_eq!(transfers.step(Event::Placed(id, Ok(()))), Vec::new());
    assert!(transfers.is_idle() && !transfers.saves_wait_for_threads());
}

/// Save All of `names`, all of message 7: each file's transfer.
fn save_all(transfers: &mut Transfers, names: &[&str]) -> Vec<(TransferId, Out)> {
    let files = names.iter().enumerate().map(|(part, name)| (file(7, &part.to_string()), (*name).to_owned()));
    let effects = transfers.step(Event::SaveAll { files: files.collect(), folder: "/home/ann/Trip".into() });
    effects.into_iter().map(|effect| started(vec![effect])).collect()
}

#[test]
fn every_file_of_a_message_is_a_save_of_its_own_in_the_folder_chosen() {
    let root = TempDir::new().unwrap();
    let mut transfers = transfers(&root);
    let saves = save_all(&mut transfers, &["IMG.jpg", "Plan.pdf", "IMG.jpg"]);
    let places: Vec<(String, usize)> = saves
        .iter()
        .map(|(id, out)| match only(transfers.step(at(*id, out))) {
            Effect::Place { to: Destination::Folder { folder, name, nth }, .. } => {
                assert_eq!(folder, PathBuf::from("/home/ann/Trip"));
                (name, nth)
            }
            other => panic!("it goes in the folder: {other:?}"),
        })
        .collect();
    // Those that share a name are numbered in the order the message lists them.
    assert_eq!(places, [("IMG.jpg".into(), 1), ("Plan.pdf".into(), 1), ("IMG.jpg".into(), 2)]);
    assert_eq!(transfers.state(MessageId(7), "2"), FileState::Saving);
    for (id, _) in saves {
        assert_eq!(transfers.step(Event::Placed(id, Ok(()))), Vec::new());
    }
    assert!(transfers.is_idle());
}

#[test]
fn what_couldnt_be_saved_of_several_is_said_in_one_message_once_all_are_over() {
    let root = TempDir::new().unwrap();
    let mut transfers = transfers(&root);
    let saves = save_all(&mut transfers, &["a.pdf", "b.pdf", "c.pdf", "d.pdf"]);
    let ends = [Err("disk full".to_owned()), Ok(()), Err("disk full".to_owned())];
    for ((id, out), end) in saves.iter().zip(ends) {
        transfers.step(at(*id, out));
        assert_eq!(transfers.step(Event::Placed(*id, end)), Vec::new(), "not before the last is over");
    }
    let last = saves[3].0;
    transfers.step(without(last, &[7]));
    assert_eq!(
        told(transfers.step(failed(7, UNREACHED))),
        "Couldn’t save “a.pdf” and “c.pdf”: disk full. Couldn’t save “d.pdf”. The server can’t be reached."
    );
    assert!(transfers.is_idle());
}

/// Printing messages 7 and 8: the transfer.
fn print(transfers: &mut Transfers) -> TransferId {
    let messages = vec![MessageId(7), MessageId(8)];
    let asked = only(transfers.step(Event::Print { subject: "Re: a/b".into(), messages: messages.clone() }));
    let Effect::WritePage { id, messages: printed, failed, out } = asked else { panic!("a page is written") };
    assert_eq!((printed, failed), (messages, Failed::new()));
    assert!(path(&out).ends_with(format!("Files/Opened/print-{id}/Re- a-b.html")), "{out:?}");
    id
}

#[test]
fn a_page_waits_for_every_message_it_prints() {
    let root = TempDir::new().unwrap();
    let mut transfers = transfers(&root);
    let id = print(&mut transfers);
    let asked = transfers.step(without(id, &[7, 8]));
    assert_eq!(asked, [Effect::Fetch(MessageId(7)), Effect::Fetch(MessageId(8))]);
    assert_eq!(transfers.step(came(8)), Vec::new(), "one is still on its way");
    // One that can't be had is printed as far as it is known, with why.
    let Effect::WritePage { failed, out, .. } = only(transfers.step(failed(7, UNREACHED))) else {
        panic!("the page is written")
    };
    assert_eq!(failed, [(MessageId(7), UNREACHED.to_owned())].into());
    let messages = vec![MessageId(7), MessageId(8)];
    let late = Effect::OpenLate { path: path(&out), name: "Re: a/b".into(), messages };
    assert_eq!(only(transfers.step(at(id, &out))), late);
}

#[test]
fn a_page_of_nothing_but_previews_isnt_printed() {
    let root = TempDir::new().unwrap();
    let mut transfers = transfers(&root);
    let id = print(&mut transfers);
    transfers.step(without(id, &[7, 8]));
    transfers.step(failed(7, UNREACHED));
    assert_eq!(told(transfers.step(failed(8, UNREACHED))), "Couldn’t print “Re: a/b”. The server can’t be reached.");
    assert!(transfers.is_idle());
}

#[test]
fn a_message_that_came_and_still_isnt_here_ends_the_wait() {
    let root = TempDir::new().unwrap();
    let mut transfers = transfers(&root);
    let id = print(&mut transfers);
    transfers.step(without(id, &[7]));
    transfers.step(came(7));
    let Effect::WritePage { failed, .. } = only(transfers.step(without(id, &[7]))) else {
        panic!("the page is written with what is here")
    };
    assert_eq!(failed, [(MessageId(7), NOT_SENT.to_owned())].into());
}

#[test]
fn what_waits_for_a_message_that_goes_on_as_another_waits_for_that_one() {
    let root = TempDir::new().unwrap();
    let mut transfers = transfers(&root);
    let (id, _) = started(transfers.step(open(7, "2", "Plan.pdf")));
    transfers.step(without(id, &[7]));
    let page = print(&mut transfers);
    transfers.step(without(page, &[7, 8]));
    transfers.step(failed(8, "No connection."));

    transfers.rename(|message| MessageId(message.0 + 10));
    assert_eq!(transfers.state(MessageId(17), "2"), FileState::Opening);
    assert_eq!(transfers.state(MessageId(7), "2"), FileState::Idle);
    assert!(transfers.step(came(7)).is_empty());
    let [Effect::Write { file: written, .. }, Effect::WritePage { messages, failed, .. }] =
        &transfers.step(came(17))[..]
    else {
        panic!("both go on")
    };
    assert_eq!(*written, file(17, "2"));
    assert_eq!((messages.as_slice(), failed.len()), (&[MessageId(17), MessageId(18)][..], 1));
    assert!(failed.contains_key(&MessageId(18)));
}
