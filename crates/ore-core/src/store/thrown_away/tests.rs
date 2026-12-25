use crate::store::sync::tests::{HOME, WORK, at, header, inbox, listed, mailbox, name, named, reference, upserts};
use crate::{
    AccountId, Action, Call, Change, ChangeSet, Flags, MailIntent, MailStore, MailboxId, MessageId, Outcome, SyncScope,
    Undo, Work,
};

/// HOME's "1", filed in folders under a name it keeps wherever it is moved, and WORK's "w1", which
/// carries labels: each in its Inbox, read.
fn store() -> (MailStore, MessageId, MessageId) {
    let mut store = listed();
    let read = |remote| crate::Header { flags: Flags::SEEN, ..header(remote, &["INBOX"], 10) };
    store.apply_changes(HOME, upserts(inbox(), vec![read("1")])).unwrap();
    store.apply_changes(WORK, upserts(SyncScope::Account, vec![read("w1")])).unwrap();
    let (one, w1) = (named(&store, HOME, "1"), named(&store, WORK, "w1"));
    (store, one, w1)
}

fn act(store: &mut MailStore, action: Action, id: MessageId, seconds: i64) -> Undo {
    store.apply(&MailIntent::one(action, id), at(seconds)).unwrap()
}

/// `account`'s server says "1" or "w1" is filed in `mailboxes` now.
fn placed(store: &mut MailStore, account: AccountId, remote: &str, mailboxes: &[&str]) {
    let placements = vec![(reference(remote), mailboxes.iter().map(|m| name(m)).collect())];
    store.apply_changes(account, ChangeSet { placements, ..ChangeSet::new(SyncScope::Account) }).unwrap();
}

/// Has `account`'s server do all it is asked at `seconds`.
fn asked(store: &mut MailStore, account: AccountId, seconds: i64) -> Vec<Call> {
    let calls = store.claim(account, at(seconds));
    for call in &calls {
        let renamed = call.references.iter().map(|name| (name.clone(), name.clone())).collect();
        store.answer(call, Outcome::Done { renamed }, at(seconds));
    }
    calls
}

fn shown_in(store: &MailStore, id: MessageId) -> Vec<MailboxId> {
    store.message(id).unwrap().mailboxes.to_vec()
}

fn unread() -> Work {
    Work::Change(Change { set: Flags::empty(), clear: Flags::SEEN, refile: None })
}

#[test]
fn a_snooze_that_ends_brings_back_no_mail_thrown_away_elsewhere_meanwhile() {
    let (mut store, one, w1) = store();
    for (account, id, remote, trash) in [(HOME, one, "1", "Trash"), (WORK, w1, "w1", "TRASH")] {
        act(&mut store, Action::Snooze { until: at(100) }, id, 0);
        asked(&mut store, account, 5);
        // Ore opens past its time, and wakes it before its server says what became of it.
        assert_eq!(store.wake_snoozed(at(200)), [id]);
        placed(&mut store, account, remote, &[trash]);
        assert_eq!(shown_in(&store, id), [mailbox(&store, account, trash)], "{remote}");
        let calls = asked(&mut store, account, 205);
        assert_eq!(calls.iter().map(|call| &call.work).collect::<Vec<_>>(), [&unread()], "{remote}");
    }
}

#[test]
fn a_change_offline_kept_from_its_server_brings_back_no_mail_thrown_away_since() {
    let (mut store, one, w1) = store();
    for (account, id, remote, trash) in [(HOME, one, "1", "Trash"), (WORK, w1, "w1", "TRASH")] {
        act(&mut store, Action::Snooze { until: at(100) }, id, 0);
        asked(&mut store, account, 5);
        store.wake_snoozed(at(100));
        let calls = store.claim(account, at(105));
        store.answer(&calls[0], Outcome::Later, at(106));
        placed(&mut store, account, remote, &[trash]);
        assert_eq!(shown_in(&store, id), [mailbox(&store, account, trash)], "{remote}");
        let calls = asked(&mut store, account, 500);
        assert_eq!(calls.iter().map(|call| &call.work).collect::<Vec<_>>(), [&unread()], "{remote}");
    }
}

#[test]
fn a_snoozed_message_thrown_away_elsewhere_is_snoozed_no_more() {
    let (mut store, one, w1) = store();
    for (account, id, remote, junk) in [(HOME, one, "1", "Junk"), (WORK, w1, "w1", "SPAM")] {
        act(&mut store, Action::Snooze { until: at(100) }, id, 0);
        asked(&mut store, account, 5);
        placed(&mut store, account, remote, &[junk]);
        assert_eq!(store.snoozed_until(id), None, "{remote}");
        placed(&mut store, account, remote, &["INBOX"]);
        assert!(store.message(id).unwrap().is_read(), "{remote}: out of there again, it comes back as it was");
    }
}

#[test]
fn a_message_taken_out_of_trash_here_or_put_there_goes_as_the_person_had_it() {
    let (mut store, one, w1) = store();
    for (account, id, remote, trash) in [(HOME, one, "1", "Trash"), (WORK, w1, "w1", "TRASH")] {
        let inbox = mailbox(&store, account, "INBOX");
        let undo = act(&mut store, Action::Trash, id, 0);
        let calls = store.claim(account, at(5));
        store.undo(&undo, at(6));
        // The server's own word on what it was just asked.
        placed(&mut store, account, remote, &[trash]);
        assert_eq!(shown_in(&store, id), [inbox], "{remote}: taken back here since");
        store.answer(&calls[0], Outcome::Done { renamed: Vec::new() }, at(7));
        asked(&mut store, account, 11);
        assert_eq!(*store.server_copy(id).unwrap().mailboxes, [inbox], "{remote}");

        act(&mut store, Action::MarkJunk, id, 20);
        placed(&mut store, account, remote, &[trash]);
        assert!(store.is_junk(store.message(id).unwrap()), "{remote}: junk, thrown away elsewhere or not");
    }
}

#[test]
fn a_label_and_a_flag_go_on_with_a_message_thrown_away_elsewhere() {
    let (mut store, _, w1) = store();
    let design = mailbox(&store, WORK, "Label_1");
    act(&mut store, Action::Labels { add: vec![design], remove: Vec::new() }, w1, 0);
    act(&mut store, Action::Flag(true), w1, 0);
    placed(&mut store, WORK, "w1", &["TRASH"]);
    assert_eq!(shown_in(&store, w1), [mailbox(&store, WORK, "TRASH"), design]);
    assert!(store.message(w1).unwrap().is_flagged());
}
