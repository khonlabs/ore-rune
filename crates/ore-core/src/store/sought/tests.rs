use crate::store::sync::tests::{HOME, at, cursor, header, inbox, listed, mailbox, name, named, reference, upserts};
use crate::store::tests::{delete_forever, open_from, saved};
use crate::{
    Action, Call, ChangeSet, Flags, Header, MailIntent, MailStore, MessageId, Outcome, Scope, SyncScope, Work,
};

fn folder(remote: &str) -> SyncScope {
    SyncScope::Mailbox(name(remote))
}

/// What `scope` lists of `mail`, read through or not.
fn read(scope: SyncScope, mail: Vec<Header>, is_through: bool) -> ChangeSet {
    ChangeSet { cursor: cursor("read"), is_through, ..upserts(scope, mail) }
}

/// The message "1" of the Inbox as `mailbox`, which it was moved to, lists it: as `remote`.
fn moved(remote: &str, mailbox: &str) -> Header {
    let one = header("1", &[mailbox], 10);
    Header { reference: reference(remote), ..one }
}

/// HOME with "1" and "2" in its Inbox, both of its Archive and its Trash read.
fn synced() -> MailStore {
    let mut store = listed();
    let mail = vec![header("1", &["INBOX"], 10), header("2", &["INBOX"], 20)];
    store.apply_changes(HOME, read(inbox(), mail, true)).unwrap();
    for empty in ["Archive", "Trash"] {
        store.apply_changes(HOME, read(folder(empty), Vec::new(), true)).unwrap();
    }
    store
}

fn act(store: &mut MailStore, action: Action, message: MessageId, seconds: i64) {
    store.apply(&MailIntent::one(action, message), at(seconds)).unwrap();
}

/// What HOME's server is asked at `seconds`.
fn asked(store: &mut MailStore, seconds: i64) -> Vec<Call> {
    store.claim(HOME, at(seconds))
}

fn done() -> Outcome {
    Outcome::Done { renamed: Vec::new() }
}

/// [`synced`], "1" put in `mailbox` by `action`, whose name there its server didn't say.
fn sought(action: Action) -> (MailStore, MessageId) {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    act(&mut store, action, one, 0);
    let calls = asked(&mut store, 5);
    store.answer(&calls[0], done(), at(6));
    assert_eq!(store.server_copy(one).unwrap().reference, None);
    (store, one)
}

/// The messages `mailbox` shows.
fn shown(store: &MailStore, remote: &str) -> Vec<MessageId> {
    store.messages_in(Scope::Mailbox(mailbox(store, HOME, remote)))
}

#[test]
fn a_message_moved_to_where_its_name_isnt_said_is_what_its_server_lists_there() {
    let (mut store, one) = sought(Action::Archive);
    assert_eq!(store.message_named(HOME, &reference("1")), None, "called so no more");
    assert_eq!(store.sought(HOME), [(folder("Archive"), 1)].into());
    let sought_there = [folder("Archive"), inbox()].map(|scope| store.sync_state(HOME, &scope).sought);
    assert_eq!(sought_there, [1, 0]);

    act(&mut store, Action::Flag(true), one, 7);
    assert_eq!(asked(&mut store, 60), [], "nothing can be asked of what has no name");
    assert_eq!((store.requests_due(HOME), store.has_unsent(HOME)), (None, true));

    let applied = store.apply_changes(HOME, read(folder("Archive"), vec![moved("A1", "Archive")], true)).unwrap();
    assert_eq!((applied.inserted, applied.arrived), (Vec::new(), Vec::new()), "no other message");
    assert_eq!((named(&store, HOME, "A1"), shown(&store, "Archive")), (one, vec![one]));
    assert!(store.message(one).unwrap().is_flagged());
    assert!(store.sought(HOME).is_empty());
    assert_eq!(asked(&mut store, 61)[0].references, [reference("A1")], "what waited goes to its name now");
}

#[test]
fn whatever_brings_a_message_sought_brings_its_name() {
    let (mut store, one) = sought(Action::Archive);
    let found = store.take_found(HOME, &[].into(), vec![upserts(folder("Archive"), vec![moved("A1", "Archive")])]);
    assert_eq!((found, named(&store, HOME, "A1")), (Ok(Vec::new()), one), "a search too");
}

#[test]
fn a_message_sought_is_gone_once_where_it_went_was_read_through_without_it() {
    let (mut store, one) = sought(Action::Archive);
    let others = || vec![Header { message_id: None, ..moved("A1", "Archive") }, header("A2", &["Archive"], 10)];
    store.apply_changes(HOME, read(folder("Archive"), others(), false)).unwrap();
    store.apply_changes(HOME, read(inbox(), vec![moved("1b", "INBOX")], true)).unwrap();
    assert!(store.message(one).is_some(), "it may be in what is yet to be read, and nowhere else");
    store.apply_changes(HOME, read(folder("Archive"), others(), true)).unwrap();
    assert!(store.message(one).is_none());
}

#[test]
fn of_messages_alike_each_is_found_once() {
    let mut store = synced();
    store.apply_changes(HOME, read(inbox(), vec![moved("1b", "INBOX")], true)).unwrap();
    let both = [named(&store, HOME, "1"), named(&store, HOME, "1b")];
    both.iter().for_each(|id| act(&mut store, Action::Archive, *id, 0));
    let calls = asked(&mut store, 5);
    store.answer(&calls[0], done(), at(6));

    let listed = ["A1", "A2", "A3"].map(|name| moved(name, "Archive")).to_vec();
    let applied = store.apply_changes(HOME, read(folder("Archive"), listed, true)).unwrap();
    let mut found = [named(&store, HOME, "A1"), named(&store, HOME, "A2")];
    found.sort_unstable();
    assert_eq!((found, applied.inserted), (both, vec![named(&store, HOME, "A3")]), "one more is another");
}

#[test]
fn a_message_deleted_for_good_before_its_name_is_known_is_deleted_once_it_is() {
    let (mut store, one) = sought(Action::Trash);
    delete_forever(&mut store, &[one], at(7));
    assert!(store.message(one).is_none());
    assert_eq!((asked(&mut store, 60), store.has_unsent(HOME)), (Vec::new(), true));
    assert_eq!(store.sync_state(HOME, &folder("Trash")).sought, 1);

    let applied = store.apply_changes(HOME, read(folder("Trash"), vec![moved("T1", "Trash")], true)).unwrap();
    assert_eq!((applied.inserted, shown(&store, "Trash")), (Vec::new(), Vec::new()), "it doesn't come back");
    let calls = asked(&mut store, 61);
    assert_eq!((&calls[0].work, &calls[0].references[..]), (&Work::DeleteForever, &[reference("T1")][..]));

    let (mut store, one) = sought(Action::Trash);
    delete_forever(&mut store, &[one], at(7));
    store.apply_changes(HOME, read(folder("Trash"), Vec::new(), true)).unwrap();
    assert!(!store.has_unsent(HOME), "gone from there already");
}

/// [`synced`], "1" being moved to `mailbox` by `action`, by a try whose answer never came.
fn moving(action: Action) -> (MailStore, MessageId) {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    act(&mut store, action, one, 0);
    let calls = asked(&mut store, 5);
    store.answer(&calls[0], Outcome::Later, at(6));
    (store, one)
}

#[test]
fn a_message_that_may_have_been_moved_is_never_shown_twice() {
    let (mut store, one) = moving(Action::Archive);
    let archived = || read(folder("Archive"), vec![moved("A1", "Archive")], true);
    store.apply_changes(HOME, archived()).unwrap();
    assert_eq!((shown(&store, "Archive"), shown(&store, "INBOX").len()), (vec![one], 1));
    let state = store.sync_state(HOME, &folder("Archive"));
    assert!(state.sought == 1 && state.lacks(&reference("A1")), "to be listed again");

    // Nothing was where it had been: it had moved.
    let calls = asked(&mut store, 3_000);
    store.answer(&calls[0], done(), at(3_001));
    store.apply_changes(HOME, archived()).unwrap();
    assert_eq!((named(&store, HOME, "A1"), shown(&store, "Archive")), (one, vec![one]));

    // Refused, what is there is another.
    let (mut store, one) = moving(Action::Archive);
    store.apply_changes(HOME, archived()).unwrap();
    let calls = asked(&mut store, 3_000);
    store.answer(&calls[0], Outcome::Refused, at(3_001));
    store.apply_changes(HOME, archived()).unwrap();
    let copy = named(&store, HOME, "A1");
    assert_eq!((shown(&store, "Archive"), shown(&store, "INBOX").contains(&one)), (vec![copy], true));
}

#[test]
fn a_message_deleted_for_good_while_it_may_be_moving_is_deleted_wherever_it_is() {
    let (mut store, one) = moving(Action::Trash);
    delete_forever(&mut store, &[one], at(7));
    let calls = asked(&mut store, 7);
    assert_eq!((&calls[0].work, &calls[0].references[..]), (&Work::DeleteForever, &[reference("1")][..]));
    store.answer(&calls[0], done(), at(8));

    store.apply_changes(HOME, read(folder("Trash"), vec![moved("T1", "Trash")], true)).unwrap();
    assert!(shown(&store, "Trash").is_empty());
    assert_eq!(asked(&mut store, 9)[0].references, [reference("T1")]);
}

#[test]
fn a_message_deleted_for_good_whose_mailbox_was_numbered_anew_as_it_was_moved_is_deleted_wherever_it_is() {
    for (there, listed) in [("INBOX", inbox()), ("Trash", folder("Trash"))] {
        let (mut store, one) = moving(Action::Trash);
        let two = named(&store, HOME, "2");
        store.apply_changes(HOME, ChangeSet { reset: true, ..read(inbox(), Vec::new(), false) }).unwrap();
        delete_forever(&mut store, &[one], at(7));
        assert_eq!(store.unsent_changes(HOME), 1);

        store.apply_changes(HOME, read(listed, vec![moved("9", there)], true)).unwrap();
        assert!(shown(&store, there).iter().all(|id| *id == two), "{there}: it doesn't come back");
        assert_eq!(asked(&mut store, 9)[0].references, [reference("9")], "{there}");
    }
}

#[test]
fn a_message_deleted_for_good_while_it_is_moved_is_sought_until_its_server_says_what_became_of_it() {
    let renamed = Outcome::Done { renamed: vec![(reference("1"), reference("T1"))] };
    for (answer, is_sought) in
        [(renamed, false), (Outcome::Gone, false), (Outcome::Refused, false), (done(), true), (Outcome::Later, true)]
    {
        let mut store = synced();
        let one = named(&store, HOME, "1");
        act(&mut store, Action::Trash, one, 0);
        let calls = asked(&mut store, 5);
        delete_forever(&mut store, &[one], at(6));
        store.answer(&calls[0], answer.clone(), at(7));

        assert_eq!(!store.sought(HOME).is_empty(), is_sought, "{answer:?}");
        let alike = read(folder("Trash"), vec![moved("T2", "Trash")], true);
        store.apply_changes(HOME, alike).unwrap();
        assert_eq!(shown(&store, "Trash").is_empty(), is_sought, "{answer:?}: another that says the same");
    }
}

#[test]
fn a_mailbox_numbered_anew_keeps_its_mail_and_what_was_done_to_it() {
    let mut store = synced();
    let (one, two) = (named(&store, HOME, "1"), named(&store, HOME, "2"));
    act(&mut store, Action::Flag(true), one, 0);
    act(&mut store, Action::Mute(false), two, 0);
    let anew = ChangeSet { reset: true, ..read(inbox(), Vec::new(), false) };
    store.apply_changes(HOME, anew).unwrap();
    assert_eq!(shown(&store, "INBOX"), [two, one], "there still, as far as is known");
    assert_eq!(asked(&mut store, 60), []);

    let applied = store.apply_changes(HOME, read(inbox(), vec![moved("9", "INBOX")], true)).unwrap();
    assert_eq!((applied.arrived, named(&store, HOME, "9")), (Vec::new(), one));
    assert_eq!(shown(&store, "INBOX"), [one], "gone from there meanwhile");
    let calls = asked(&mut store, 61);
    let flagged = matches!(&calls[0].work, Work::Change(change) if change.set == Flags::FLAGGED);
    assert_eq!((flagged, &calls[0].references[..]), (true, &[reference("9")][..]));
}

#[test]
fn what_is_sought_is_saved_and_restored() {
    let (mut store, one) = sought(Action::Trash);
    let two = named(&store, HOME, "2");
    act(&mut store, Action::Trash, two, 7);
    let calls = asked(&mut store, 12);
    store.answer(&calls[0], done(), at(13));
    delete_forever(&mut store, &[two], at(14));

    let mut restored = open_from(saved(&store.take_changes())).unwrap();
    assert_eq!(restored.sought(HOME), [(folder("Trash"), 2)].into());
    let two_moved = Header { reference: reference("T2"), ..header("2", &["Trash"], 20) };
    let trash = read(folder("Trash"), vec![moved("T1", "Trash"), two_moved], true);
    restored.apply_changes(HOME, trash).unwrap();
    assert_eq!((named(&restored, HOME, "T1"), shown(&restored, "Trash")), (one, vec![one]));
    assert_eq!(asked(&mut restored, 15)[0].references, [reference("T2")]);
    let changes = restored.take_changes();
    assert_eq!(changes.no_longer_sought().collect::<Vec<_>>(), [(two, mailbox(&store, HOME, "Trash"))]);
}
