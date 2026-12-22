use std::sync::Arc;

use ore_core::{Category, Flags, Refile, Timestamp};

use super::*;
use crate::gmail::testing::{self, Gmail, message};

/// What the store holds of the account, as far as reading goes: what it read, and how far.
#[derive(Default)]
struct Held {
    state: SyncState,
}

impl Held {
    /// Takes `changes` in as the store applies them.
    fn take(&mut self, changes: &ChangeSet) {
        if changes.reset {
            self.state = SyncState::default();
        }
        self.state.known.extend(changes.upserts.iter().map(|header| header.reference.clone()));
        for gone in &changes.vanished {
            self.state.known.remove(gone);
        }
        if let Some(cursor) = &changes.cursor {
            self.state.progress.cursor = Some(cursor.clone());
        }
        self.state.progress.reached_end |= changes.reached_end;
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
fn a_cursor_reads_what_it_writes_and_nothing_else() {
    let cursor = Cursor { history: 412, back: Some(1_796_600_000_123), first_left: 50, sorted: true };
    assert_eq!(cursor.write().as_str(), "gmail2:412:1796600000123:50");
    assert_eq!(Cursor::of(&cursor.write()), Some(cursor));
    let unread = Cursor { back: None, ..cursor };
    assert_eq!(Cursor::of(&unread.write()), Some(unread));
    let unsorted = Cursor { sorted: false, ..cursor };
    assert_eq!(unsorted.write().as_str(), "gmail1:412:1796600000123:50", "as Ore wrote it before it read categories");
    assert_eq!(Cursor::of(&unsorted.write()), Some(unsorted));
    for foreign in ["imap1:3:4", "gmail2:x:-:0", "gmail2:1:-:0:extra", "gmail2:1:-"] {
        assert_eq!(Cursor::of(&SyncCursor::new(foreign)), None, "{foreign}");
    }
}

#[test]
fn a_first_read_lists_the_newest_mail_a_batch_at_a_time() {
    let (gmail, ids) = filled(120);
    let mut held = Held::default();
    let read = held.sync(&api(&gmail));
    assert_eq!(read.iter().map(|changes| changes.upserts.len()).collect::<Vec<_>>(), [50, 50, 20]);
    // Newest first.
    assert_eq!(references(&read[0])[..2], [ids[119].as_str(), ids[118].as_str()]);
    assert!(ids.iter().all(|id| held.holds(id)));
    assert!(read[2].reached_end && held.state.progress.reached_end);
    let header = &read[0].upserts[0];
    assert_eq!(header.mailboxes, [RemoteMailboxId::new("INBOX")]);
    assert_eq!(header.flags, Flags::empty());
    assert_eq!(held.cursor(), Cursor { history: 220, back: Some(at(0).as_millisecond()), first_left: 0, sorted: true });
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

#[test]
fn mail_that_came_in_one_second_is_read_back_whole() {
    let gmail = Gmail::new();
    let ids: Vec<String> = (0..60)
        .map(|n| gmail.put(&message("a@example.com", &format!("{n}"), &format!("{n}@x")), &["INBOX"], at(0)))
        .collect();
    let mut held = Held::default();
    let read = held.sync(&api(&gmail));
    assert_eq!(read.iter().map(|changes| changes.upserts.len()).collect::<Vec<_>>(), [50, 10]);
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

    // Labelled, it is in a mailbox; starred, it is in none Ore lacks it in.
    gmail.relabel(&ids[0], &["Label_1"], &[]);
    gmail.relabel(&ids[1], &["STARRED"], &[]);
    let read = held.sync(&api);
    assert_eq!(references(&read[0]), [ids[0].as_str()]);
    assert_eq!(read[0].upserts[0].mailboxes, [RemoteMailboxId::new("INBOX"), RemoteMailboxId::new("Label_1")]);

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
fn a_history_gmail_no_longer_keeps_reads_the_account_anew() {
    let (gmail, ids) = filled(2);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    gmail.delete(&ids[0]);
    gmail.forget_history();
    let read = held.sync(&api);
    assert!(read[0].reset);
    assert_eq!(references(&read[0]), [ids[1].as_str()]);
    assert!(!held.holds(&ids[0]));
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
}

#[test]
fn headers_are_read_in_batches() {
    let (gmail, _) = filled(45);
    let mut held = Held::default();
    held.sync(&api(&gmail));
    let urls: Vec<String> = gmail.asked().iter().map(|request| request.url.clone()).collect();
    assert!(urls[0].ends_with("/profile?fields=historyId"));
    assert!(urls[1].contains("/messages?includeSpamTrash=true&maxResults=100"));
    // 45 headers, at most 20 a batch; then the labels, to file them by.
    assert_eq!(urls[2..].iter().filter(|url| url.ends_with("/batch/gmail/v1")).count(), 3);
    assert!(urls[5].ends_with("/labels"));
    assert_eq!(urls.len(), 6);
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
