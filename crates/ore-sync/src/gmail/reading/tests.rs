mod behind;
mod disorder;

use std::sync::Arc;

use ore_core::{Attachments, Category, Change, Flags, Progress, Refile, RemoteMailboxId, SyncCursor, Timestamp};
use ore_net::FetchError;

use super::*;
use crate::gmail::testing::{self, Gmail, message};
use crate::google::testing::tokens;
use crate::quota::testing::Stopwatch;
use crate::session::{known, learn};

/// What the store holds of the account, as far as reading goes: what it read, and how far.
#[derive(Default)]
struct Held {
    state: SyncState,
    /// When the newest message it was ever given was received.
    newest: Timestamp,
}

impl Held {
    /// Takes `changes` in as the store applies them.
    fn take(&mut self, changes: &ChangeSet) {
        if changes.reset {
            self.state = SyncState::default();
        }
        learn(&mut self.state.known, changes.upserts.iter().map(|header| header.reference.clone()));
        for gone in changes.vanished.iter().chain(&changes.left_out) {
            self.state.known.remove(gone);
        }
        if let Some(cursor) = &changes.cursor {
            self.state.progress.cursor = Some(cursor.clone());
        }
        self.state.progress.reached_end |= changes.reached_end;
        self.newest = changes.upserts.iter().map(|header| header.received).fold(self.newest, Timestamp::max);
        if !changes.more() {
            self.state.progress.new_since.get_or_insert(self.newest);
        }
    }

    /// Reads on until Gmail has no more to say: each change set read.
    fn sync(&mut self, api: &Api) -> Vec<ChangeSet> {
        let mut labels = labels(api);
        let mut read = Vec::new();
        loop {
            let changes = sync(api, &mut labels, &self.state).unwrap();
            self.take(&changes);
            let more = changes.more();
            read.push(changes);
            if !more {
                return read;
            }
        }
    }

    fn cursor(&self) -> Cursor {
        Cursor::of(self.state.progress.cursor.as_ref().unwrap()).unwrap()
    }

    fn holds(&self, id: &str) -> bool {
        self.state.known.contains(&RemoteRef::new(id))
    }
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_600_000 + second).unwrap()
}

/// Gmail with `count` messages in the Inbox, a minute apart, the newest last: their ids.
fn filled(count: usize) -> (Arc<Gmail>, Vec<String>) {
    let gmail = Gmail::new();
    let ids = (0..count)
        .map(|n| {
            let source = message("Ploy <ploy@example.com>", &format!("Note {n}"), &format!("note-{n}@example.com"));
            gmail.put(&source, &["INBOX", "UNREAD"], at(60 * i64::try_from(n).unwrap()))
        })
        .collect();
    (gmail, ids)
}

fn api(gmail: &Arc<Gmail>) -> Api {
    testing::account(gmail).api
}

/// The account's labels, not listed yet.
fn labels(api: &Api) -> Labels {
    Labels::new(api.clone())
}

fn references(changes: &ChangeSet) -> Vec<&str> {
    changes.upserts.iter().map(|header| header.reference.as_str()).collect()
}

#[test]
fn an_account_nothing_happens_in_is_read_each_time() {
    let (gmail, ids) = filled(3);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    let read_to = held.cursor();

    let quiet = sync(&api, &mut labels(&api), &held.state).expect("a history with nothing in it is no failure");
    held.take(&quiet);
    assert_eq!((references(&quiet), held.cursor()), (vec![], read_to));

    // After news too: what came is read, and the history has nothing past it.
    gmail.relabel(&ids[0], &["STARRED"], &[]);
    assert_eq!(held.sync(&api)[0].changed.len(), 1);
    assert_eq!(held.sync(&api)[0].changed, []);
}

#[test]
fn a_first_read_lists_the_newest_mail_a_batch_at_a_time() {
    let (gmail, ids) = filled(120);
    let mut held = Held::default();
    let read = held.sync(&api(&gmail));
    let listed: Vec<usize> = read.iter().map(|changes| changes.upserts.len()).collect();
    assert_eq!(listed, [20, 30, 50, 20], "the first as soon as one request can bring them");
    // Newest first.
    assert_eq!(references(&read[0])[..2], [ids[119].as_str(), ids[118].as_str()]);
    assert!(ids.iter().all(|id| held.holds(id)));
    assert!(read[3].reached_end && held.state.progress.reached_end);
    let header = &read[0].upserts[0];
    assert_eq!(header.mailboxes, [RemoteMailboxId::new("INBOX")]);
    assert_eq!(header.flags, Flags::empty());
    let read_to = Cursor {
        history: 220,
        back: Some(at(0).as_millisecond()),
        left: Left::Nothing,
        sorted: true,
        failing: Vec::new(),
    };
    assert_eq!(held.cursor(), read_to);
}

#[test]
fn a_first_read_stops_at_its_size_and_older_mail_is_read_back_after() {
    let (gmail, ids) = filled(260);
    let api = api(&gmail);
    let mut held = Held::default();
    let read = held.sync(&api);
    assert_eq!(read.iter().map(|changes| changes.upserts.len()).sum::<usize>(), FIRST_READ);
    assert!(!held.state.progress.reached_end);
    assert!(held.holds(&ids[60]) && !held.holds(&ids[59]));

    let older = older(&api, &mut labels(&api), &held.state).unwrap();
    assert_eq!(older.reading, Reading::Back);
    assert_eq!(references(&older)[..2], [ids[59].as_str(), ids[58].as_str()]);
    assert_eq!(older.upserts.len(), 50);
    assert!(!older.reached_end);
    held.take(&older);
    let last = super::older(&api, &mut labels(&api), &held.state).unwrap();
    assert_eq!(last.upserts.len(), 10);
    assert!(last.reached_end);
    held.take(&last);
    assert!(ids.iter().all(|id| held.holds(id)));
    // Reading back leaves where the history was read up to as it was.
    assert_eq!(held.cursor().history, 360);
}

/// The Inbox of an account most of whose mail was archived.
#[test]
fn a_label_is_read_back_without_the_rest_of_the_account() {
    let (gmail, _) = filled(0);
    let put =
        |label: &str, n: i64| gmail.put(&message("a@example.com", "x", &format!("{label}-{n}@x")), &[label], at(n));
    let inbox: Vec<String> = (0..120).map(|n| put("INBOX", n)).collect();
    (120..120 + 600).for_each(|n| drop(put("SENT", n)));
    let (api, mut held) = (api(&gmail), Held::default());
    held.sync(&api);
    assert!(inbox.iter().all(|id| !held.holds(id)), "none is among the newest");

    let label = RemoteMailboxId::new("INBOX");
    let mut progress = Progress::default();
    let mut read = Vec::new();
    while !progress.reached_end {
        let state = SyncState { progress: progress.clone(), ..held.state.clone() };
        let changes = older_under(&api, &mut labels(&api), &label, &state).unwrap();
        assert_eq!(changes.scope, SyncScope::Mailbox(label.clone()));
        read.push(changes.upserts.len());
        learn(&mut held.state.known, changes.upserts.iter().map(|header| header.reference.clone()));
        progress = Progress { cursor: changes.cursor, reached_end: changes.reached_end, ..progress };
    }
    assert_eq!(read, [50, 50, 20], "a batch at a time, and nothing twice");
    assert!(inbox.iter().all(|id| held.holds(id)));
}

/// A message that carries a file.
const FILED: &[u8] = b"From: a@example.com\r\nSubject: Filed\r\nMIME-Version: 1.0\r\n\
    Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nHello\r\n\
    --b\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=a.pdf\r\n\r\nx\r\n--b--\r\n";

/// Between a quiet label's few messages lie more of the account's with files than Gmail lists on a page.
#[test]
fn a_message_of_a_quiet_label_carries_its_file_however_much_mail_came_since() {
    let gmail = Gmail::new();
    let first = gmail.put(FILED, &["Label_1"], at(0));
    (1..=600).for_each(|n| drop(gmail.put(FILED, &["SENT"], at(n))));
    gmail.put(&message("a@example.com", "Plain", "plain@x"), &["Label_1"], at(601));
    gmail.label("Label_1", "Quiet");
    let api = api(&gmail);
    let read = older_under(&api, &mut labels(&api), &RemoteMailboxId::new("Label_1"), &SyncState::default()).unwrap();
    let carries: Vec<(&str, bool)> = read
        .upserts
        .iter()
        .map(|header| (header.reference.as_str(), header.attachments == Attachments::Unlisted { files: true }))
        .collect();
    assert_eq!(carries.len(), 2);
    assert!(carries.contains(&(first.as_str(), true)), "{carries:?}");
}

#[test]
fn older_mail_is_listed_in_brief_with_whether_it_carries_files() {
    let gmail = Gmail::new();
    let plain = gmail.put(&message("a@example.com", "Plain", "plain@x"), &["INBOX"], at(0));
    let filed = gmail.put(FILED, &["INBOX"], at(60));
    let mut held = Held::default();
    let read = held.sync(&api(&gmail));
    let files: Vec<(&str, &Attachments)> =
        read[0].upserts.iter().map(|header| (header.reference.as_str(), &header.attachments)).collect();
    let (with, without) = (Attachments::Unlisted { files: true }, Attachments::Unlisted { files: false });
    assert_eq!(files, [(filed.as_str(), &with), (plain.as_str(), &without)]);
    assert_eq!(read[0].upserts[0].subject, "Filed");
    let urls: Vec<String> = gmail.asked().iter().map(|request| request.url.clone()).collect();
    assert!(!urls.iter().any(|url| url.contains("format=full")));
}

/// Messages of Google's old chat, which Gmail keeps among the mail under a label of their own.
#[test]
fn chats_are_no_mail() {
    let (gmail, ids) = filled(260);
    let chat = |n: usize| {
        let source = message("ploy@example.com", "Chat", &format!("chat-{n}@example.com"));
        gmail.put(&source, &["CHAT"], at(60 * i64::try_from(n).unwrap() + 1))
    };
    (0..260).for_each(|n| drop(chat(n)));
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    assert_eq!(held.state.known.iter().count(), FIRST_READ, "none counts for mail");
    while !held.state.progress.reached_end {
        let back = older(&api, &mut labels(&api), &held.state).unwrap();
        held.take(&back);
    }
    assert!(ids.iter().all(|id| held.holds(id)) && held.state.known.iter().count() == ids.len());

    let said = chat(300);
    let read = held.sync(&api);
    assert!(read.iter().all(|changes| changes.upserts.is_empty()) && !held.holds(&said), "{read:?}");
    gmail.forget_history();
    let missed = chat(301);
    held.sync(&api);
    assert!(!held.holds(&missed));
    let survey = surveying::survey(&api, &mut labels(&api), &held.state).unwrap();
    assert_eq!((survey.lacking, survey.standings.len()), (Vec::new(), ids.len()));
    let again = refetch(&api, &mut labels(&api), &[RemoteRef::new(said.as_str())]).unwrap();
    assert_eq!(again.vanished.len(), 1, "one Ore took for mail goes");
}

/// Gmail names in its history more new messages than one batch lists, and has none of the newest.
#[test]
fn new_mail_gone_before_it_is_read_keeps_nothing_else_waiting() {
    let (gmail, ids) = filled(3);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    let put = |n: usize| {
        let source = message("ploy@example.com", "Late", &format!("late-{n}@example.com"));
        gmail.put(&source, &["INBOX"], at(60 * i64::try_from(n).unwrap()))
    };
    let kept = put(100);
    let gone: Vec<String> = (101..101 + 2 * BATCH).map(put).collect();
    gmail.unsaid(|gmail| gone.iter().for_each(|id| gmail.delete(id)));
    let read = held.sync(&api);
    assert_eq!(read.len(), 1, "{read:?}");
    assert_eq!((references(&read[0]), read[0].vanished.len()), (vec![kept.as_str()], 0));
    assert_eq!(read[0].came.as_deref(), Some(&[RemoteRef::new(kept.as_str())][..]));
    assert_eq!(held.state.known.iter().count(), ids.len() + 1);
}

#[test]
fn mail_that_came_in_one_second_is_read_back_whole() {
    let gmail = Gmail::new();
    let ids: Vec<String> = (0..60)
        .map(|n| gmail.put(&message("a@example.com", &format!("{n}"), &format!("{n}@x")), &["INBOX"], at(0)))
        .collect();
    let mut held = Held::default();
    let read = held.sync(&api(&gmail));
    assert_eq!(read.iter().map(|changes| changes.upserts.len()).collect::<Vec<_>>(), [20, 30, 10]);
    assert!(ids.iter().all(|id| held.holds(id)));
    assert!(held.state.progress.reached_end);
}

#[test]
fn an_empty_account_is_read_to_its_end_at_once() {
    let gmail = Gmail::new();
    let api = api(&gmail);
    let mut held = Held::default();
    let read = held.sync(&api);
    assert_eq!(read.len(), 1);
    assert!(read[0].upserts.is_empty() && read[0].reached_end);
    assert!(older(&api, &mut labels(&api), &held.state).unwrap().reached_end);
}

#[test]
fn the_history_brings_mail_that_came_labels_changed_and_messages_deleted() {
    let (gmail, ids) = filled(3);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);

    let new = gmail.put(&message("mika@example.com", "Lunch", "lunch@example.com"), &["INBOX", "UNREAD"], at(600));
    gmail.relabel(&ids[0], &["STARRED"], &["UNREAD", "INBOX"]);
    gmail.delete(&ids[1]);
    let read = held.sync(&api);
    let [changes] = read.as_slice() else { panic!("{}", read.len()) };
    assert_eq!(references(changes), [new.as_str()]);
    let first = RemoteRef::new(ids[0].as_str());
    let refile = Refile::Labels { add: vec![], remove: vec![RemoteMailboxId::new("INBOX")] };
    let read_starred_and_archived =
        Change { set: Flags::SEEN | Flags::FLAGGED, clear: Flags::empty(), refile: Some(refile) };
    assert_eq!(changes.changed, [(first, read_starred_and_archived)]);
    assert_eq!(changes.vanished, [RemoteRef::new(ids[1].as_str())]);
    assert!(!changes.reset && !changes.more());
    assert_eq!(held.cursor().history, gmail_history(&gmail));

    // Read up to the present, the history has nothing to say.
    let quiet = sync(&api, &mut labels(&api), &held.state).unwrap();
    assert!(quiet.upserts.is_empty() && quiet.changed.is_empty() && quiet.vanished.is_empty());
}

#[test]
fn labels_put_on_and_taken_off_again_change_a_message_by_what_they_left() {
    let (gmail, ids) = filled(2);
    gmail.label("Label_1", "Travel");
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);

    gmail.relabel(&ids[0], &["Label_1", "TRASH"], &["INBOX"]);
    gmail.relabel(&ids[0], &["INBOX"], &["TRASH", "UNREAD"]);
    gmail.relabel(&ids[0], &["UNREAD"], &[]);
    let read = held.sync(&api);
    let mailboxes = |labels: &[&str]| labels.iter().map(|label| RemoteMailboxId::new(*label)).collect();
    let refile = Refile::Labels { add: mailboxes(&["INBOX", "Label_1"]), remove: mailboxes(&["TRASH"]) };
    let change = Change { set: Flags::empty(), clear: Flags::SEEN, refile: Some(refile) };
    assert_eq!(read[0].changed, [(RemoteRef::new(ids[0].as_str()), change)]);
}

/// Some of the history's records name a message, and say nothing of what happened to it.
#[test]
fn a_message_the_history_only_names_is_read_whole_and_came_when_it_is_new() {
    let (gmail, ids) = filled(210);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    let new = gmail.untold(|gmail| {
        gmail.relabel(&ids[209], &["STARRED"], &["INBOX"]);
        gmail.delete(&ids[208]);
        gmail.relabel(&ids[0], &["STARRED"], &[]);
        gmail.put(&message("a@example.com", "x", "new@y"), &["INBOX"], at(90_000))
    });

    let read = held.sync(&api);
    let [changes] = &read[..] else { panic!("one read: {read:?}") };
    let starred = &changes.upserts[0];
    assert_eq!(references(changes), [ids[209].as_str(), ids[0].as_str(), new.as_str()]);
    assert!(starred.flags.contains(Flags::FLAGGED) && starred.mailboxes.is_empty(), "as it is now: {starred:?}");
    assert_eq!(changes.vanished, [RemoteRef::new(ids[208].as_str())]);
    assert_eq!(changes.came, Some(vec![RemoteRef::new(new)]), "the first was there before Ore read the account");
}

#[test]
fn a_label_deleted_since_files_nothing_and_one_made_since_does() {
    let (gmail, ids) = filled(2);
    gmail.label("Label_1", "Travel");
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    let mut labels = labels(&api);
    labels.list().unwrap();

    gmail.relabel(&ids[0], &["Label_1", "STARRED"], &[]);
    gmail.remove_label("Label_1");
    gmail.label("Label_2", "Taxes");
    gmail.relabel(&ids[1], &["Label_2"], &[]);
    let changes = sync(&api, &mut labels, &held.state).unwrap();
    let starred = Change { set: Flags::FLAGGED, clear: Flags::empty(), refile: None };
    let filed = Refile::Labels { add: vec![RemoteMailboxId::new("Label_2")], remove: vec![] };
    let labelled = Change { set: Flags::empty(), clear: Flags::empty(), refile: Some(filed) };
    let [first, second] = [&ids[0], &ids[1]].map(|id| RemoteRef::new(id.as_str()));
    assert_eq!(changes.changed, [(first, starred), (second, labelled)]);

    // Asked for the labels again once, Gmail isn't for the one it no longer lists.
    let listed = |gmail: &Gmail| gmail.asked().iter().filter(|request| request.url.ends_with("/labels")).count();
    let before = listed(&gmail);
    sync(&api, &mut labels, &held.state).unwrap();
    assert_eq!(listed(&gmail), before);
}

#[test]
fn a_page_of_the_history_with_nothing_in_it_is_read_past() {
    let (gmail, ids) = filled(1);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    gmail.relabel(&ids[0], &["STARRED"], &[]);
    gmail.leave_first_history_page_empty();
    let read = held.sync(&api);
    let [changes] = read.as_slice() else { panic!("{}", read.len()) };
    assert_eq!(changes.changed.len(), 1);
    assert_eq!(held.cursor().history, gmail_history(&gmail));
}

/// The history's number at Gmail now.
fn gmail_history(gmail: &Arc<Gmail>) -> u64 {
    let profile: serde_json::Value = testing::account(gmail).api.get("/profile", cost::PROFILE).unwrap().unwrap();
    profile["historyId"].as_str().unwrap().parse().unwrap()
}

#[test]
fn mail_ore_lacks_is_listed_when_it_is_filed_anew_or_taken_out_of_spam_or_trash() {
    let (gmail, ids) = filled(260);
    gmail.label("Label_1", "Travel");
    gmail.relabel(&ids[3], &["TRASH"], &["INBOX"]);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    assert!(ids[..4].iter().all(|id| !held.holds(id)));

    // Labelled, it is in a mailbox; starred, it is in Flagged, which shows all there is.
    gmail.relabel(&ids[0], &["Label_1"], &[]);
    gmail.relabel(&ids[1], &["STARRED"], &[]);
    gmail.relabel(&ids[2], &[], &["UNREAD"]);
    let read = held.sync(&api);
    assert_eq!(references(&read[0]), [ids[0].as_str(), ids[1].as_str()]);
    assert_eq!(read[0].upserts[0].mailboxes, [RemoteMailboxId::new("INBOX"), RemoteMailboxId::new("Label_1")]);
    assert_eq!(read[0].came, Some(Vec::new()), "neither came: they were there all along");

    // Out of Trash, it is back in All Mail.
    gmail.relabel(&ids[3], &[], &["TRASH"]);
    let read = held.sync(&api);
    assert_eq!(references(&read[0]), [ids[3].as_str()]);
    assert!(read[0].upserts[0].mailboxes.is_empty());
}

#[test]
fn a_long_history_is_read_a_batch_at_a_time() {
    let (gmail, _) = filled(1);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    let came: Vec<String> = (0..70)
        .map(|n| gmail.put(&message("a@example.com", "x", &format!("{n}@y")), &["INBOX"], at(1_000 + n)))
        .collect();
    let read = held.sync(&api);
    assert_eq!(read.iter().map(|changes| changes.upserts.len()).collect::<Vec<_>>(), [50, 20]);
    assert!(read[0].more() && !read[1].more());
    assert_eq!(read[0].all_since, None, "more that came is left");
    assert!(came.iter().all(|id| held.holds(id)));
}

#[test]
fn a_message_never_changes_to_what_a_long_history_only_passed_through() {
    let (gmail, ids) = filled(2);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    // Snoozed on Gmail's page, and back days later: Ore, closed meanwhile, reads it all at once.
    gmail.relabel(&ids[0], &[], &["INBOX"]);
    gmail.relabel(&ids[1], &["STARRED"], &[]);
    for n in 0..BATCH + 10 {
        gmail.put(&message("ploy@example.com", "Hi", &format!("late{n}@example.com")), &["INBOX"], at(9_000));
    }
    gmail.relabel(&ids[0], &["INBOX"], &[]);

    let read = held.sync(&api);
    let listed: Vec<usize> = read.iter().map(|changes| changes.upserts.len()).collect();
    assert_eq!(listed, [BATCH, 10], "mail that came is listed a batch at a time");
    let back = Refile::Labels { add: vec![RemoteMailboxId::new("INBOX")], remove: vec![] };
    let left = Change { set: Flags::empty(), clear: Flags::empty(), refile: Some(back) };
    for changes in &read {
        let mut to_first = changes.changed.iter().filter(|(message, _)| message.as_str() == ids[0]);
        assert!(to_first.all(|(_, change)| *change == left), "{:?}", changes.changed);
    }
    let starred = |changes: &ChangeSet| changes.changed.iter().any(|(message, _)| message.as_str() == ids[1]);
    assert!(starred(&read[0]), "what did change does with the first of it");
    assert_eq!(held.cursor().history, gmail_history(&gmail));
}

#[test]
fn new_mail_is_listed_first_however_much_else_changed() {
    let (gmail, ids) = filled(1);
    gmail.label("Label_1", "Travel");
    let old: Vec<String> = (0..200)
        .map(|n| gmail.put(&message("a@example.com", "x", &format!("{n}@old")), &["TRASH"], at(-1_000 - n)))
        .collect();
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    held.state.known = known([RemoteRef::new(ids[0].as_str())]);

    // Everything in the Trash is put back before two messages come.
    for id in &old {
        gmail.relabel(id, &["Label_1"], &["TRASH"]);
    }
    let new = [1, 2].map(|n| gmail.put(&message("b@example.com", "New", &format!("{n}@new")), &["INBOX"], at(n)));
    let read = held.sync(&api);
    assert_eq!(references(&read[0])[..2], [new[1].as_str(), new[0].as_str()], "the newest first");
    assert_eq!(read[0].came, Some(new.iter().map(|id| RemoteRef::new(id.as_str())).collect()));
    assert_eq!((read[0].more(), read[0].all_since), (true, Some(Timestamp::UNIX_EPOCH)), "none that came is left");
    assert!(old.iter().all(|id| held.holds(id)));
    let listed: Vec<&str> = read.iter().flat_map(references).collect();
    assert_eq!(listed.len(), 202, "each once");
    assert_eq!(held.cursor().history, gmail_history(&gmail));
}

#[test]
fn mail_come_by_beside_sync_is_said_to_have_come_and_not_listed_again() {
    let (gmail, _) = filled(1);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    let new = RemoteRef::new(gmail.put(&message("a@example.com", "x", "new@x"), &["INBOX", "UNREAD"], at(600)));
    // Its conversation was opened before sync read on, and it was starred after.
    learn(&mut held.state.known, [new.clone()]);
    gmail.relabel(new.as_str(), &["STARRED"], &[]);
    let read = held.sync(&api);
    let [changes] = read.as_slice() else { panic!("{}", read.len()) };
    assert_eq!(changes.came, Some(vec![new.clone()]));
    assert!(changes.upserts.is_empty());
    let starred = Change { set: Flags::FLAGGED, clear: Flags::empty(), refile: None };
    assert_eq!(changes.changed, [(new, starred)]);
}

#[test]
fn a_draft_no_more_is_listed_whole() {
    let gmail = Gmail::new();
    let draft = gmail.put(&message("me@example.com", "Hi", "draft@x"), &["DRAFT"], at(0));
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    gmail.relabel(&draft, &["SENT"], &["DRAFT"]);
    let read = held.sync(&api);
    assert_eq!(references(&read[0]), [draft.as_str()]);
    assert_eq!(read[0].upserts[0].mailboxes, [RemoteMailboxId::new("SENT")]);
    assert!(read[0].changed.is_empty());
}

#[test]
fn mail_deleted_for_good_here_is_listed_only_once_taken_out_of_the_trash() {
    let (gmail, ids) = filled(3);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    for id in &ids {
        let message = RemoteRef::new(id.as_str());
        held.state.known.remove(&message);
        held.state.let_go.insert(message);
        gmail.relabel(id, &["TRASH"], &["INBOX"]);
    }
    let read = held.sync(&api);
    assert!(read[0].upserts.is_empty());

    gmail.relabel(&ids[0], &["INBOX"], &["TRASH"]);
    gmail.relabel(&ids[1], &["STARRED"], &["UNREAD"]);
    gmail.delete(&ids[2]);
    let read = held.sync(&api);
    assert_eq!(references(&read[0]), [ids[0].as_str()]);
    assert_eq!(read[0].vanished, [RemoteRef::new(ids[2].as_str())], "there is nothing left to keep from coming back");
}

#[test]
fn a_history_gmail_no_longer_keeps_leaves_what_ore_holds_and_reads_what_came_since() {
    let (gmail, ids) = filled(260);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    let back = older(&api, &mut labels(&api), &held.state).unwrap();
    held.take(&back);
    assert!(held.holds(&ids[10]) && !held.holds(&ids[9]));
    let read_back_to = held.cursor().back;

    gmail.delete(&ids[100]);
    gmail.relabel(&ids[50], &["STARRED", "CATEGORY_UPDATES"], &["INBOX", "UNREAD"]);
    let came: Vec<String> = (0..70)
        .map(|n| gmail.put(&message("a@example.com", "x", &format!("{n}@y")), &["INBOX"], at(90_000 + n)))
        .collect();
    gmail.forget_history();
    let read = held.sync(&api);
    assert!(read.iter().all(|changes| !changes.reset && !changes.reached_end));

    // What Ore holds first: each message as it stands, and none forgotten.
    let caught = &read[0];
    assert!(caught.upserts.is_empty() && caught.more());
    assert_eq!(caught.left_out, [RemoteRef::new(ids[100].as_str())], "gone, or passed over");
    assert!(caught.vanished.is_empty());
    assert_eq!(caught.placements.len(), 249);
    let first = RemoteRef::new(ids[50].as_str());
    assert!(caught.placements.contains(&(first.clone(), Vec::new())));
    assert!(caught.categories.contains(&(first.clone(), Category::Updates)));
    let read_and_starred = Change { set: Flags::SEEN | Flags::FLAGGED, clear: Flags::DRAFT, refile: None };
    assert!(caught.changed.contains(&(first, read_and_starred)), "what Gmail keeps no mark of is left as it was");

    // Then what came, newest first, a batch at a time, and the history from there on.
    assert_eq!(read[1..].iter().map(|changes| changes.upserts.len()).collect::<Vec<_>>(), [50, 20, 0]);
    assert_eq!(references(&read[1])[0], came[69]);
    let all_since: Vec<_> = read.iter().map(|changes| changes.all_since).collect();
    let nothing_left = Some(Timestamp::UNIX_EPOCH);
    assert_eq!(all_since, [None, Some(at(90_045)), nothing_left, nothing_left]);
    let said: HashSet<&RemoteRef> = read.iter().flat_map(|changes| changes.came.iter().flatten()).collect();
    assert!(came.iter().all(|id| held.holds(id) && said.contains(&RemoteRef::new(id.as_str()))));
    assert!(!held.holds(&ids[9]), "older mail is still to be read back");
    assert_eq!(held.cursor().back, read_back_to, "from where it was left");
    assert_eq!((held.cursor().history, held.cursor().left), (gmail_history(&gmail), Left::Nothing));
}

#[test]
fn a_history_gmail_takes_for_none_of_its_own_is_as_good_as_gone() {
    let (gmail, ids) = filled(3);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    gmail.relabel(&ids[0], &["STARRED"], &[]);
    let came = gmail.put(&message("a@example.com", "x", "came@y"), &["INBOX"], at(900));
    gmail.take_history_for_invalid();
    let read = held.sync(&api);
    assert!(
        read[0]
            .changed
            .iter()
            .any(|(message, change)| { message.as_str() == ids[0] && change.set.contains(Flags::FLAGGED) })
    );
    assert!(held.holds(&came), "the account goes on being read");
}

#[test]
fn what_changes_while_ore_catches_up_is_read_after() {
    let (gmail, ids) = filled(3);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    gmail.put(&message("a@example.com", "x", "while-away@x"), &["INBOX"], at(600));
    gmail.forget_history();
    let mut labels = labels(&api);
    let caught = sync(&api, &mut labels, &held.state).unwrap();
    held.take(&caught);
    gmail.relabel(&ids[0], &["STARRED"], &[]);
    let late = gmail.put(&message("a@example.com", "x", "late@x"), &["INBOX"], at(700));
    let read = held.sync(&api);
    assert!(held.holds(&late));
    let starred = Change { set: Flags::FLAGGED, clear: Flags::empty(), refile: None };
    let changed: Vec<_> = read.iter().flat_map(|changes| &changes.changed).collect();
    assert_eq!(changed, [&(RemoteRef::new(ids[0].as_str()), starred)]);
}

/// Weeks of mail came while Ore was closed: what comes now doesn't wait for all of it to be listed.
#[test]
fn mail_that_comes_while_a_long_gap_is_listed_comes_before_the_rest_of_it() {
    let (gmail, ids) = filled(3);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    let away: Vec<String> = (0..120)
        .map(|n| gmail.put(&message("a@example.com", "x", &format!("{n}@away")), &["INBOX"], at(600 + n)))
        .collect();
    gmail.forget_history();
    let mut labels = labels(&api);
    for _ in 0..2 {
        let changes = sync(&api, &mut labels, &held.state).unwrap();
        held.take(&changes);
    }
    assert!(held.holds(&away[119]) && !held.holds(&away[0]), "a batch of them listed");

    gmail.relabel(&ids[0], &["STARRED"], &[]);
    let late = gmail.put(&message("a@example.com", "x", "late@x"), &["INBOX"], at(900));
    let now = sync(&api, &mut labels, &held.state).unwrap();
    held.take(&now);
    assert_eq!((references(&now), now.changed.len(), now.more()), (vec![late.as_str()], 1, true));
    assert_eq!(now.all_since, Some(at(695)), "only what came before the middle of the batch may be left");
    held.sync(&api);
    assert!(away.iter().all(|id| held.holds(id)), "and the rest of them after");
    assert_eq!(held.cursor().left, Left::Nothing);
}

/// Nothing happened to the account since Ore read it, long ago enough for Gmail to have let go of its
/// history: there is nothing to catch up with, and asking for more of it would never end.
#[test]
fn a_history_gmail_let_go_of_with_nothing_since_says_nothing_changed() {
    let (gmail, _) = filled(3);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    gmail.lose_history();
    let read = held.sync(&api);
    let [changes] = &read[..] else { panic!("one read: {read:?}") };
    assert!(changes.placements.is_empty() && changes.upserts.is_empty() && changes.vanished.is_empty());
}

#[test]
fn a_message_gmail_fails_on_holds_up_none_of_the_rest_and_comes_once_it_can() {
    let (gmail, ids) = filled(1);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    let new = [1, 2, 3].map(|n| gmail.put(&message("a@example.com", "x", &format!("{n}@new")), &["INBOX"], at(n)));
    gmail.fail_on(&new[1]);
    held.sync(&api);
    assert!(held.holds(&new[0]) && held.holds(&new[2]) && !held.holds(&new[1]));
    assert_eq!(held.cursor().failing, [Failing { id: new[1].clone(), came: true }]);
    assert_eq!(held.cursor().history, gmail_history(&gmail), "the history is read on all the same");

    gmail.relabel(&ids[0], &["STARRED"], &[]);
    assert_eq!(held.sync(&api)[0].changed.len(), 1);
    assert_eq!(held.cursor().failing, [Failing { id: new[1].clone(), came: true }], "still");

    gmail.heal();
    let read = held.sync(&api);
    assert_eq!(references(&read[0]), [new[1].as_str()]);
    assert_eq!(read[0].came, Some(vec![RemoteRef::new(new[1].as_str())]));
    assert!(held.cursor().failing.is_empty());
}

#[test]
fn a_message_ore_holds_that_gmail_fails_on_changes_all_the_same_and_is_read_whole_once_it_can() {
    let (gmail, ids) = filled(1);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    gmail.fail_on(&ids[0]);
    gmail.relabel(&ids[0], &["CATEGORY_UPDATES", "STARRED"], &[]);
    let read = held.sync(&api);
    let starred = Change { set: Flags::FLAGGED, clear: Flags::empty(), refile: None };
    assert_eq!(read[0].changed, [(RemoteRef::new(ids[0].as_str()), starred)]);
    gmail.heal();
    let read = held.sync(&api);
    assert_eq!(read[0].upserts[0].category, Category::Updates);
}

#[test]
fn a_message_gmail_failed_on_is_let_go_once_deleted() {
    let (gmail, _) = filled(1);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    let new = gmail.put(&message("a@example.com", "x", "new@x"), &["INBOX"], at(600));
    gmail.fail_on(&new);
    held.sync(&api);
    assert_eq!(held.cursor().failing, [Failing { id: new.clone(), came: true }]);
    gmail.delete(&new);
    held.sync(&api);
    assert!(held.cursor().failing.is_empty());
}

#[test]
fn gmail_failing_on_every_message_of_many_is_asked_again_later() {
    let (gmail, _) = filled(1);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    for n in 0..5 {
        let id = gmail.put(&message("a@example.com", "x", &format!("{n}@new")), &["INBOX"], at(600 + n));
        gmail.fail_on(&id);
    }
    let failed = sync(&api, &mut labels(&api), &held.state);
    assert!(matches!(failed, Err(ServerError::Unavailable(_))), "{failed:?}");
    gmail.heal();
    assert_eq!(held.sync(&api)[0].upserts.len(), 5);
}

#[test]
fn a_cursor_this_session_didnt_write_reads_the_account_anew() {
    let (gmail, ids) = filled(1);
    let mut held = Held::default();
    held.state.progress.cursor = Some(SyncCursor::new("imap1:9:9"));
    let read = held.sync(&api(&gmail));
    assert!(read[0].reset);
    assert_eq!(references(&read[0]), [ids[0].as_str()]);
    // Nor is mail read back under it.
    let mut stale = SyncState::default();
    stale.progress.cursor = Some(SyncCursor::new("imap1:9:9"));
    assert_eq!(older(&api(&gmail), &mut labels(&api(&gmail)), &stale).unwrap(), ChangeSet::older(SyncScope::Account));
}

#[test]
fn messages_are_read_again_and_those_gone_vanish() {
    let (gmail, ids) = filled(2);
    gmail.relabel(&ids[0], &["STARRED"], &[]);
    gmail.delete(&ids[1]);
    let references = [RemoteRef::new(ids[0].as_str()), RemoteRef::new(ids[1].as_str())];
    let changes = refetch(&api(&gmail), &mut labels(&api(&gmail)), &references).unwrap();
    assert_eq!(changes.upserts.len(), 1);
    assert!(changes.upserts[0].flags.contains(Flags::FLAGGED));
    assert_eq!(changes.vanished, [references[1].clone()]);
    assert_eq!(changes.cursor, None);
}

#[test]
fn a_message_is_read_whole_from_its_source() {
    let (gmail, ids) = filled(1);
    let api = api(&gmail);
    assert_eq!(source(&api, &RemoteRef::new(ids[0].as_str())).unwrap(), gmail.source_of(&ids[0]).unwrap());
    assert!(matches!(source(&api, &RemoteRef::new("gone")), Err(ServerError::Refused(_))));

    let asked = &gmail.asked()[0];
    assert!(asked.takes > LONGEST_SOURCE / 3 * 4, "written out in base64: {}", asked.takes);
    gmail.cut_off(FetchError::TooLarge);
    let refused = source(&api, &RemoteRef::new(ids[0].as_str()));
    assert_eq!(refused, Err(ServerError::Refused("It’s larger than Ore reads.".to_owned())));
}

#[test]
fn a_message_opened_never_waits_for_the_mail_ore_is_reading() {
    let (gmail, ids) = filled(FIRST_READ);
    let stopwatch = Stopwatch::new();
    let api = Api::new(gmail.clone(), tokens(gmail.clone()), stopwatch.clone());
    let mut held = Held::default();
    held.sync(&api);
    let waits = stopwatch.waits().len();
    assert!(waits > 0, "the first read takes more than a minute's quota");
    source(&api, &RemoteRef::new(ids[0].as_str())).unwrap();
    gmail.put(&message("a@example.com", "x", "new@x"), &["INBOX"], at(90_000));
    held.sync(&api);
    assert_eq!(stopwatch.waits().len(), waits, "nor does new mail");
}

#[test]
fn a_batch_of_the_newest_mail_is_here_before_the_quota_has_ore_wait() {
    let (gmail, _) = filled(FIRST_READ);
    let stopwatch = Stopwatch::new();
    let api = Api::new(gmail.clone(), tokens(gmail.clone()), stopwatch.clone());
    let (mut held, mut labels) = (Held::default(), labels(&api));
    while held.state.known.iter().count() < BATCH {
        let changes = sync(&api, &mut labels, &held.state).unwrap();
        held.take(&changes);
    }
    assert!(stopwatch.waits().is_empty());
}

#[test]
fn headers_are_read_in_batches() {
    let (gmail, _) = filled(45);
    let mut held = Held::default();
    held.sync(&api(&gmail));
    let asked = gmail.asked();
    let asked: Vec<&str> = asked
        .iter()
        .map(|request| match request.url.split('?').next().unwrap() {
            _ if request.url.contains("labelIds=CHAT") => "chats",
            path if path.ends_with("/batch/gmail/v1") => "batch",
            path => path.rsplit('/').next().unwrap(),
        })
        .collect();
    // The chats among the mail, to pass over, then all of it; the labels, to file it by, once.
    assert_eq!(asked[..5], ["profile", "chats", "messages", "batch", "labels"]);
    assert_eq!(
        asked[5..],
        ["messages", "chats", "messages", "batch", "batch", "messages"],
        "which of them carry files, then 25 headers, at most 20 a batch"
    );
}

#[test]
fn mail_gmail_sorts_again_is_sorted_again_here() {
    let (gmail, ids) = filled(2);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);

    gmail.relabel(&ids[0], &["CATEGORY_UPDATES"], &[]);
    gmail.relabel(&ids[0], &["CATEGORY_PERSONAL"], &["CATEGORY_UPDATES"]);
    gmail.relabel(&ids[1], &["CATEGORY_PROMOTIONS"], &["CATEGORY_PERSONAL"]);
    let read = held.sync(&api);
    let [changes] = read.as_slice() else { panic!("{}", read.len()) };
    let sorted: Vec<_> = changes.upserts.iter().map(|header| (header.reference.as_str(), header.category)).collect();
    assert_eq!(sorted, [(ids[0].as_str(), Category::Primary), (ids[1].as_str(), Category::Promotions)]);
    assert!(changes.changed.is_empty(), "each is read whole");
}

#[test]
fn mail_read_before_ore_read_categories_is_sorted_once_along_with_what_is_new() {
    let (gmail, ids) = filled(3);
    let api = api(&gmail);
    gmail.relabel(&ids[0], &["CATEGORY_UPDATES"], &[]);
    let mut held = Held::default();
    held.sync(&api);
    held.state.progress.cursor = Some(Cursor { sorted: false, ..held.cursor() }.write());

    // Older mail read back in between leaves it for the next sync.
    let back = older(&api, &mut labels(&api), &held.state).unwrap();
    held.take(&back);
    assert!(!held.cursor().sorted);

    let new = gmail.put(&message("mika@example.com", "Lunch", "lunch@example.com"), &["INBOX"], at(600));
    let read = held.sync(&api);
    let [changes] = read.as_slice() else { panic!("{}", read.len()) };
    assert!(!changes.reset, "what Ore holds stays");
    assert_eq!(references(changes), [new.as_str()], "mail that came arrives as ever");
    let of = |id: &String| changes.categories.iter().find(|(message, _)| message.as_str() == id).unwrap().1;
    assert_eq!((of(&ids[0]), of(&ids[1]), of(&ids[2])), (Category::Updates, Category::Primary, Category::Primary));
    assert!(held.cursor().sorted);
    assert!(held.sync(&api).iter().all(|changes| changes.categories.is_empty()), "asked for once");
}
