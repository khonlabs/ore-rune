use std::ops::Deref;
use std::path::Path;
use std::sync::Arc;

use jiff::Timestamp;
use ore_core::filter::{Actions, Criteria, Filter};
use ore_core::formatting::{Line, Mark, Marked};
use ore_core::search::BodyIndex;
use ore_core::{
    Account, AccountEdit, AccountId, Action, Address, Attachment, Attachments, Body, Category, ChangeSet, Changes,
    Directory, Discarded, Draft, DraftId, DraftVersion, Enclosed, Enclosure, Flags, Formatting, Header, InlineImage,
    LeftOut, MailIntent, MailStore, Mailbox, MailboxId, MailboxRole, MessageId, Missing, NewMessage,
    OutgoingAttachment, Prefill, Progress, Provider, Reading, RemoteMailbox, RemoteMailboxId, RemoteRef, SaveOutcome,
    Saved, SavedMessage, SearchQuery, Security, Server, ServerCopy, Servers, Stamp, SyncCursor, SyncScope, Unsubscribe,
    fixture,
};
use rusqlite::{Connection, StatementStatus};

use super::*;

mod speed;

pub(crate) const HOME: AccountId = AccountId(1);
const INBOX: MailboxId = MailboxId(1);
const TRASH: MailboxId = MailboxId(2);
const PROJECTS: MailboxId = MailboxId(3);

/// What undoes each step of the schema after the first, in order.
const UNDO: &[&str] = &[
    "DROP TABLE search_words; DROP TABLE search_thai;",
    "DROP TABLE file; ALTER TABLE attachment DROP COLUMN sent_as;",
    "DROP TABLE draft;",
    "DROP TABLE outbox_file; DROP TABLE outbox;",
    "DROP TABLE sync_progress; DROP TABLE server_filed; DROP TABLE server_copy; ALTER TABLE mailbox DROP COLUMN remote;",
    "DROP TABLE doomed; DROP TABLE waiting; DROP TABLE request_mailbox; DROP TABLE request;",
    "DROP TABLE upload;",
    "DROP TABLE account_server;",
    "ALTER TABLE sync_progress DROP COLUMN caught_up;",
    "DROP TABLE logo;",
    "ALTER TABLE message DROP COLUMN unlisted_files;",
    "DROP TABLE calendar_request; DROP TABLE calendar_event; DROP TABLE calendar; DROP TABLE calendar_account;",
    "DROP TABLE refused_draft;",
    "DROP TABLE scrub_due; DROP TABLE secret_to_forget;",
    "DROP TABLE chat_account; DROP TABLE chat;",
    "DROP TABLE snooze;",
    "ALTER TABLE body DROP COLUMN unsubscribe; ALTER TABLE body DROP COLUMN unsubscribe_by;",
    "DROP TABLE mute;",
    "DROP TABLE outbox_image; DROP TABLE draft_image; ALTER TABLE outbox DROP COLUMN enclosure; \
     ALTER TABLE draft DROP COLUMN enclosure;",
    "ALTER TABLE outbox DROP COLUMN formatting; ALTER TABLE draft DROP COLUMN formatting;",
    "DROP TABLE outbox_picture; DROP TABLE draft_picture;",
    "ALTER TABLE message DROP COLUMN size;",
    "ALTER TABLE account DROP COLUMN filters; ALTER TABLE account DROP COLUMN blocked;",
    "ALTER TABLE account DROP COLUMN sorted; ALTER TABLE message DROP COLUMN category;",
    "ALTER TABLE message DROP COLUMN list_id;",
    "",
    "DROP TABLE last_message;",
    "ALTER TABLE outbox DROP COLUMN filed_as; ALTER TABLE server_copy DROP COLUMN wording; \
     ALTER TABLE attachment DROP COLUMN given_name;",
    "ALTER TABLE sync_progress ADD COLUMN caught_up INTEGER NOT NULL DEFAULT 0; \
     UPDATE sync_progress SET caught_up = new_since IS NOT NULL; \
     ALTER TABLE sync_progress DROP COLUMN new_since;",
    "DROP TABLE last_mailbox;",
    "DROP TABLE deed;",
    "DROP TABLE stray;",
    "ALTER TABLE message DROP COLUMN files_read;",
    "ALTER TABLE server_copy DROP COLUMN version;",
    "DROP TABLE leftover; ALTER TABLE outbox DROP COLUMN asked; ALTER TABLE outbox DROP COLUMN looks;
     ALTER TABLE outbox DROP COLUMN left_name; ALTER TABLE outbox DROP COLUMN left_as;",
    "ALTER TABLE doomed DROP COLUMN version; ALTER TABLE doomed DROP COLUMN draft_copy; \
     CREATE TABLE of_draft (account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE, \
         draft TEXT NOT NULL, since INTEGER NOT NULL, PRIMARY KEY (account, draft)) STRICT, WITHOUT ROWID; \
     INSERT INTO of_draft SELECT account, draft, max(since) FROM stray GROUP BY account, draft; \
     DROP TABLE stray; ALTER TABLE of_draft RENAME TO stray;",
    "ALTER TABLE mailbox DROP COLUMN within;",
    "CREATE INDEX address_email ON address (email);",
    "DROP TABLE sought;",
    "ALTER TABLE outbox DROP COLUMN untold_since; \
     ALTER TABLE outbox DROP COLUMN maybe_sent_as; ALTER TABLE outbox DROP COLUMN left_out; \
     ALTER TABLE draft DROP COLUMN maybe_sent_as; ALTER TABLE draft DROP COLUMN left_out;",
    "ALTER TABLE sync_progress DROP COLUMN read_to;",
    "CREATE INDEX message_account ON message (account); CREATE INDEX filed_mailbox ON filed (mailbox); \
     CREATE INDEX server_filed_mailbox ON server_filed (mailbox);",
    "",
];

/// Leaves the file at `path` as the Ore at schema `version` left its mail: every later step
/// undone, and the file at that version.
pub(crate) fn as_left_by(path: &Path, version: usize) {
    let connection = Connection::open(path).unwrap();
    for undo in UNDO[version - 1..].iter().rev() {
        connection.execute_batch(undo).unwrap();
    }
    connection.pragma_update(None, "user_version", version as i64).unwrap();
}

/// All the mail a database holds, as it reads it: the messages, their copies on their servers, and what
/// is beside them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Kept {
    pub messages: Vec<(MessageId, NewMessage)>,
    pub servers: Vec<(MessageId, ServerCopy)>,
    pub beside: Saved,
}

impl Deref for Kept {
    type Target = Saved;

    fn deref(&self) -> &Saved {
        &self.beside
    }
}

impl Database {
    /// What [`load`](Self::load) makes its store of.
    pub(crate) fn kept(&self) -> Result<Kept, Error> {
        let mut kept = Kept { beside: load::saved(&self.connection)?, ..Kept::default() };
        load::messages(&self.connection, |messages| {
            for saved in messages {
                let SavedMessage { id, message, server } = saved?;
                kept.messages.push((id, message));
                kept.servers.extend(server.map(|copy| (id, copy)));
            }
            Ok(kept)
        })
    }
}

/// What `changes` hold, as a database would read it back: the accounts in sidebar order.
pub(crate) fn saved(changes: &Changes) -> Kept {
    let mut accounts: Vec<_> = changes.accounts().collect();
    accounts.sort_by_key(|record| record.position);
    let beside = Saved {
        // The file keeps mailboxes by id; a restored store puts them back in sidebar order.
        accounts: accounts
            .into_iter()
            .map(|record| {
                let mut mailboxes = record.mailboxes.clone();
                mailboxes.sort_by_key(|mailbox| mailbox.id);
                (record.account.clone(), mailboxes)
            })
            .collect(),
        drafts: changes.messages().filter_map(|m| Some((m.id, changes.draft(m.id)?.clone()))).collect(),
        outbox: changes.queued().cloned().collect(),
        sent_copies: changes.sent_copies().cloned().collect(),
        leftovers: changes.leftovers().cloned().collect(),
        progress: changes
            .progress()
            .map(|(account, scope, progress)| (account, scope.clone(), progress.clone()))
            .collect(),
        requests: changes.messages().filter_map(|m| Some((m.id, changes.request(m.id)?.clone()))).collect(),
        waiting: changes.messages().filter_map(|m| Some((m.id, changes.waiting(m.id)?))).collect(),
        doomed: changes.doomed().map(|(account, name, deletion)| (account, name.clone(), deletion.clone())).collect(),
        sought: changes.sought().map(|(id, mailbox, sought)| (id, mailbox, sought.clone())).collect(),
        uploads: changes.messages().filter_map(|m| Some((m.id, changes.upload(m.id)?.clone()))).collect(),
        strays: changes.strays().map(|(upload, since)| (upload.clone(), since)).collect(),
        secrets_to_forget: changes.secrets_to_forget().collect(),
        snoozes: changes.messages().filter_map(|m| Some((m.id, changes.snoozed(m.id)?))).collect(),
        mutes: changes.messages().filter(|m| changes.muted(m.id)).map(|m| m.id).collect(),
        deeds: changes.deeds().map(|(id, deed)| (id, deed.clone())).collect(),
        last_mailbox: changes.last_mailbox(),
        last_message: changes.last_message(),
    };
    Kept {
        messages: changes.messages().map(|m| (m.id, NewMessage::from(m.clone()))).collect(),
        servers: changes.messages().filter_map(|m| Some((m.id, changes.server_copy(m.id)?.clone()))).collect(),
        beside,
    }
}

/// An account any Ore could have saved: one without servers, so the files older Ores left still
/// hold it as it was.
pub(crate) fn account(id: AccountId) -> Account {
    Account::new(id, Provider::Demo, format!("me{}@home.example", id.0), "Me")
}

/// An account that keeps its mail on an IMAP server, signing in to each of its servers its own way.
pub(crate) fn imap_account(id: AccountId) -> Account {
    let servers = Servers {
        imap: Server::new("imap.home.example", 993, Security::Tls, "me"),
        smtp: Server::new("smtp.home.example", 587, Security::StartTls, "me@home.example"),
    };
    Account { provider: Provider::Imap(servers), ..account(id) }
}

/// A store with one account, its inbox, trash and a folder, and nothing taken from it yet.
fn store() -> MailStore {
    let mut store = MailStore::new();
    let mailboxes = vec![
        Mailbox::new(INBOX, HOME, MailboxRole::Inbox, "INBOX"),
        Mailbox::new(TRASH, HOME, MailboxRole::Trash, "Trash"),
        Mailbox {
            path: vec!["Work".to_owned(), "Projects".to_owned()],
            ..Mailbox::new(PROJECTS, HOME, MailboxRole::Custom, "Projects")
        },
    ];
    store.add_account(account(HOME), mailboxes).unwrap();
    store
}

fn add(store: &mut MailStore, mailboxes: &[MailboxId], subject: &str) -> MessageId {
    store
        .ingest(NewMessage {
            account: HOME,
            mailboxes: mailboxes.to_vec(),
            from: Address::new("Ploy", "ploy@example.com").into(),
            to: [Address::new("", "me1@home.example"), Address::new("Nam", "nam@example.com")].into(),
            cc: [Address::new("Kit", "kit@example.com")].into(),
            subject: subject.to_owned(),
            preview: format!("About {subject}"),
            received: Timestamp::from_second(1_796_428_800).unwrap(),
            message_id: Some(format!("<{subject}@example.com>").into()),
            references: ["<a@example.com>".into(), "<b@example.com>".into()].into(),
            attachments: vec![Attachment {
                part: "2".to_owned(),
                name: "plan.pdf".to_owned(),
                sent_as: Some("plan.pdf[U+0007]".to_owned()),
                mime_type: "application/pdf".to_owned(),
                size: 48_213,
                content_id: None,
                inline: false,
            }]
            .into(),
            ..NewMessage::default()
        })
        .unwrap()
}

fn apply(store: &mut MailStore, action: Action, message: MessageId) {
    store.apply(&MailIntent::new(action, [message]), fixture::DAY0).unwrap();
}

pub(crate) fn rows(db: &Database, table: &str, message: MessageId) -> i64 {
    db.connection
        .query_row(&format!("SELECT count(*) FROM {table} WHERE message = ?1"), [message.0 as i64], |row| row.get(0))
        .unwrap()
}

#[test]
fn the_demo_mail_reads_back_as_it_was_saved() {
    let mut store = fixture::demo();
    let changes = store.take_changes();
    let mut db = Database::in_memory().unwrap();
    db.save(&changes).unwrap();

    let loaded = db.kept().unwrap();
    assert_eq!(loaded, saved(&changes));
    for (id, body) in changes.bodies() {
        assert_eq!(db.body(id).unwrap().as_ref(), Some(body), "the body of {id:?}");
    }
    for (id, part, data) in changes.files() {
        assert_eq!(written(&db, id, part).as_deref(), Some(data), "file {part} of {id:?}");
    }
    let restored = db.load().unwrap();
    assert_eq!(restored.accounts(), store.accounts());
    assert_eq!(restored.mailboxes(), store.mailboxes());
}

#[test]
fn a_body_reads_back_with_its_pictures() {
    let mut store = store();
    let m = add(&mut store, &[INBOX], "Logo");
    let body = Body {
        text: Some("See the logo.".to_owned()),
        html: Some("<p>See the <img src=\"cid:logo\"> logo.</p>".to_owned()),
        plain: "See the logo.".to_owned(),
        images: vec![
            InlineImage {
                content_id: "logo".to_owned(),
                mime_type: "image/png".to_owned(),
                data: Arc::from(*b"\x89PNG"),
            },
            InlineImage { content_id: "empty".to_owned(), mime_type: "image/gif".to_owned(), data: Arc::from([]) },
        ],
        unsubscribe: Some(Unsubscribe::OneClick("https://list.example/u/1".to_owned())),
    };
    store.set_body(m, body.clone()).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();

    assert_eq!(db.body(m).unwrap(), Some(body));
    assert_eq!(db.body(MessageId(m.0 + 1)).unwrap(), None, "none was saved");

    for way in [None, Some(Unsubscribe::Mail("mailto:leave@list.example".to_owned()))] {
        let body = Body { unsubscribe: way, ..Body::text("Again") };
        store.set_body(m, body.clone()).unwrap();
        db.save(&store.take_changes()).unwrap();
        assert_eq!(db.body(m).unwrap(), Some(body));
    }
}

#[test]
fn a_preview_an_earlier_ore_kept_with_a_newsletters_padding_loses_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = store();
    let previews = [
        ("Up to half off \u{34F} \u{200C}\u{A0} \u{34F}\u{200C} \u{FEFF} today", "Up to half off today"),
        ("\u{200C} \u{200C} \u{34F}", ""),
        ("👩\u{200D}🚀 می\u{200C}خواهم  มาแล้ว", "👩\u{200D}🚀 می\u{200C}خواهم มาแล้ว"),
        ("Two  spaces", "Two  spaces"),
    ];
    let messages = previews.map(|(kept, _)| store.ingest(padded(kept)).unwrap());
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 43);

    let restored = Database::open(&path).unwrap().load().unwrap();
    for (message, (_, reads)) in messages.into_iter().zip(previews) {
        assert_eq!(restored.message(message).unwrap().preview, reads);
    }
}

/// A message in the Inbox with `preview`.
fn padded(preview: &str) -> NewMessage {
    NewMessage {
        account: HOME,
        mailboxes: vec![INBOX],
        from: Address::new("Shop", "news@shop.example").into(),
        subject: "Sale".to_owned(),
        preview: preview.to_owned(),
        received: Timestamp::from_second(1_796_428_800).unwrap(),
        ..NewMessage::default()
    }
}

#[test]
fn it_says_which_messages_have_no_body_saved_in_the_order_asked() {
    let mut store = store();
    let read = add(&mut store, &[INBOX], "Read");
    let unread = add(&mut store, &[INBOX], "Not yet");
    store.set_body(read, Body::text("Here.")).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();

    let unknown = MessageId(unread.0 + 1);
    assert_eq!(db.without_bodies(&[unknown, read, unread]).unwrap(), [unknown, unread]);
    assert_eq!(db.without_bodies(&[]).unwrap(), []);
}

/// The bytes of `message`'s file `part`, as the database writes them out, which are those it gives.
fn written(db: &Database, message: MessageId, part: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let written = db.write_file(message, part, &mut out).unwrap().then_some(out);
    assert_eq!(db.file(message, part).unwrap().as_deref(), written.as_deref());
    written
}

#[test]
fn a_file_is_written_out_as_it_came_and_only_once_it_came() {
    let mut store = store();
    let m = add(&mut store, &[INBOX], "Plan");
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(written(&db, m, "2"), None, "not yet");

    // Large enough to be read in more than one go.
    let data: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    store.set_file(m, "2", Arc::from(&data[..])).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(written(&db, m, "2"), Some(data));
    assert_eq!(written(&db, m, "3"), None);
}

#[test]
fn a_message_saved_again_keeps_its_body_and_files() {
    let mut store = store();
    let m = add(&mut store, &[INBOX], "Lunch");
    store.set_body(m, Body::text("Noon?")).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();

    store.set_file(m, "2", Arc::from(&b"%PDF"[..])).unwrap();
    db.save(&store.take_changes()).unwrap();

    apply(&mut store, Action::MarkRead(true), m);
    apply(&mut store, Action::Flag(true), m);
    let changes = store.take_changes();
    assert_eq!(changes.bodies().count(), 0);
    db.save(&changes).unwrap();

    let loaded = db.kept().unwrap();
    assert_eq!(loaded.messages, [(m, NewMessage::from(store.message(m).unwrap().clone()))]);
    assert_eq!(db.body(m).unwrap(), Some(Body::text("Noon?")));
    assert_eq!(written(&db, m, "2").as_deref(), Some(&b"%PDF"[..]), "and its file");
}

#[test]
fn a_message_marked_writes_its_own_row_and_nothing_else() {
    let mut store = store();
    let m = add(&mut store, &[INBOX], "Lunch");
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();

    apply(&mut store, Action::MarkRead(true), m);
    let before = db.connection.total_changes();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.connection.total_changes() - before, 1, "not its addresses, its files or its words");
}

#[test]
fn a_statement_run_again_is_not_planned_again() {
    let db = Database::in_memory().unwrap();
    for message in 1..=3 {
        let mut addresses = db.connection.prepare_cached("SELECT name FROM address WHERE message = ?1").unwrap();
        assert!(!addresses.exists([message]).unwrap());
        assert_eq!(addresses.get_status(StatementStatus::RePrepare), 0);
    }
}

#[test]
fn a_draft_changed_on_its_server_leaves_nothing_of_what_was_read_of_it() {
    let mut store = store();
    let listing = [("INBOX", MailboxRole::Inbox), ("Drafts", MailboxRole::Drafts)];
    let listing = listing.map(|(name, role)| RemoteMailbox::new(remote(name), role, name));
    store.replace_mailboxes(HOME, listing.into()).unwrap();
    let listed = |version: &str| Header {
        flags: Flags::SEEN.union(Flags::DRAFT),
        preview: "Dear Ploy".to_owned(),
        version: Some(DraftVersion::new(version)),
        ..header("D1", "Drafts")
    };
    let changes = |version| ChangeSet { upserts: vec![listed(version)], ..ChangeSet::new(SyncScope::Account) };
    store.apply_changes(HOME, changes("1")).unwrap();
    let draft = store.message_named(HOME, &RemoteRef::new("D1")).unwrap();
    let file = Attachment { part: "2".to_owned(), name: "plan.pdf".to_owned(), ..Attachment::default() };
    let picture =
        InlineImage { content_id: "1".to_owned(), mime_type: "image/png".to_owned(), data: Arc::from(&b"cat"[..]) };
    store.set_body(draft, Body { images: vec![picture], ..Body::text("The old terms") }).unwrap();
    store.read_files(draft, vec![file]).unwrap();
    store.set_file(draft, "2", Arc::from(&b"%PDF"[..])).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();

    store.apply_changes(HOME, changes("2")).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.body(draft).unwrap(), None);
    assert_eq!(db.without_bodies(&[draft]).unwrap(), [draft], "to be read from its server");
    for table in ["attachment", "body", "inline_image", "file"] {
        assert_eq!(rows(&db, table, draft), 0, "{table}");
    }
    let finds = |word: &str| {
        let needles = SearchQuery::parse(word).body_needles();
        db.search_bodies(&needles).unwrap().has(draft, &needles[0])
    };
    assert!(!finds("terms") && finds("Dear"), "search reads how it starts until it is read again");
    assert_eq!(db.load().unwrap().message(draft), store.message(draft));
}

#[test]
fn a_message_gone_for_good_leaves_nothing_behind() {
    let mut store = store();
    let m = add(&mut store, &[TRASH], "Old");
    let kept = add(&mut store, &[INBOX], "New");
    store.set_body(m, Body::text("bye")).unwrap();
    store.set_file(m, "2", Arc::from(&b"%PDF"[..])).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();

    apply(&mut store, Action::DeleteForever, m);
    db.save(&store.take_changes()).unwrap();

    let ids: Vec<MessageId> = db.kept().unwrap().messages.into_iter().map(|(id, _)| id).collect();
    assert_eq!(ids, [kept]);
    assert_eq!(db.body(m).unwrap(), None);
    for table in ["filed", "address", "attachment", "body", "inline_image", "file"] {
        assert_eq!(rows(&db, table, m), 0, "{table}");
    }
}

#[test]
fn accounts_read_back_in_sidebar_order() {
    let mut store = MailStore::new();
    for id in [AccountId(9), AccountId(2), AccountId(5)] {
        store.add_account(account(id), Vec::new()).unwrap();
    }
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();

    let order: Vec<AccountId> = db.kept().unwrap().accounts.iter().map(|(account, _)| account.id).collect();
    assert_eq!(order, [AccountId(9), AccountId(2), AccountId(5)]);
}

#[test]
fn a_mailbox_an_account_no_longer_has_goes_with_its_filings() {
    let mut before = store();
    let m = add(&mut before, &[INBOX, PROJECTS], "Plan");
    let mut db = Database::in_memory().unwrap();
    db.save(&before.take_changes()).unwrap();

    // The same account as it now stands, without the folder, and the message filed in the inbox.
    let mut after = MailStore::new();
    after
        .add_account(
            account(HOME),
            vec![
                Mailbox::new(INBOX, HOME, MailboxRole::Inbox, "INBOX"),
                Mailbox::new(TRASH, HOME, MailboxRole::Trash, "Trash"),
            ],
        )
        .unwrap();
    db.save(&after.take_changes()).unwrap();

    let loaded = db.kept().unwrap();
    let mailboxes: Vec<MailboxId> = loaded.accounts[0].1.iter().map(|m| m.id).collect();
    assert_eq!(mailboxes, [INBOX, TRASH]);
    assert_eq!(loaded.messages[0].1.mailboxes, [INBOX], "{m:?} is still filed where it was kept");
}

#[test]
fn an_edited_and_moved_account_reads_back_as_it_now_stands() {
    let mut store = fixture::demo();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();

    let work = store.account(fixture::WORK).unwrap();
    let aliases = work.read_aliases("team@ore.example, me@elsewhere.example").unwrap();
    for edit in [
        AccountEdit::Nickname("Office".to_owned()),
        AccountEdit::DisplayName("Ploy S.".to_owned()),
        AccountEdit::Aliases(aliases),
        AccountEdit::Signature("Ploy\nOre".to_owned()),
    ] {
        store.edit_account(fixture::WORK, edit).unwrap();
    }
    store.move_account(fixture::WORK, 0).unwrap();
    db.save(&store.take_changes()).unwrap();

    let restored = db.load().unwrap();
    assert_eq!(restored.accounts(), store.accounts());
    assert_eq!(restored.mailboxes(), store.mailboxes());
}

/// How many rows of `table` name a message no longer saved.
pub(crate) fn orphans(db: &Database, table: &str, column: &str) -> i64 {
    let query = format!("SELECT count(*) FROM {table} WHERE {column} NOT IN (SELECT id FROM message)");
    db.connection.query_row(&query, [], |row| row.get(0)).unwrap()
}

#[test]
fn a_removed_account_leaves_nothing_behind() {
    let mut store = fixture::demo();
    let account = store.account(fixture::PERSONAL).unwrap();
    let draft = |id: &str| Draft {
        to: "ploy@ore.example".to_owned(),
        ..Draft::start(DraftId::new(id), &Prefill::default(), account)
    };
    let (written, sent) = (draft("D-1"), draft("D-2"));
    store.save_draft(written, None, fixture::stamp(fixture::DAY0)).unwrap();
    store.queue(sent, Stamp { date: fixture::DAY0, unique: 7 }, fixture::DAY0).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    let personal: Vec<MessageId> =
        db.kept().unwrap().messages.iter().filter(|(_, m)| m.account == fixture::PERSONAL).map(|(id, _)| *id).collect();

    store.remove_account(fixture::PERSONAL).unwrap();
    db.save(&store.take_changes()).unwrap();

    let loaded = db.kept().unwrap();
    assert_eq!(loaded.accounts.iter().map(|(account, _)| account.id).collect::<Vec<_>>(), [fixture::WORK]);
    assert!(loaded.messages.iter().all(|(_, m)| m.account == fixture::WORK));
    assert_eq!((loaded.drafts.len(), loaded.outbox.len()), (0, 0));
    for table in ["alias", "account_server", "mailbox", "message", "outbox"] {
        let query = format!("SELECT count(*) FROM {table} WHERE account = ?1");
        let rows: i64 = db.connection.query_row(&query, [fixture::PERSONAL.0 as i64], |row| row.get(0)).unwrap();
        assert_eq!(rows, 0, "{table}");
    }
    for table in ["filed", "address", "attachment", "body", "inline_image", "file", "draft"] {
        assert_eq!(orphans(&db, table, "message"), 0, "{table}");
    }
    for index in ["search_words", "search_thai"] {
        assert_eq!(orphans(&db, index, "rowid"), 0, "{index}");
    }
    assert!(personal.iter().all(|&id| db.search_text(id).unwrap().is_none()));
    let restored = db.load().unwrap();
    assert_eq!(restored.accounts(), store.accounts());
    assert_eq!(restored.mailboxes(), store.mailboxes());
}

#[test]
fn a_save_that_fails_writes_nothing() {
    let mut store = MailStore::new();
    store
        .add_account(account(AccountId(1)), vec![Mailbox::new(INBOX, AccountId(1), MailboxRole::Inbox, "INBOX")])
        .unwrap();
    // The first account's record is taken and never saved, so its message has no account to go in.
    store.take_changes();
    store.add_account(account(AccountId(2)), Vec::new()).unwrap();
    store.ingest(NewMessage { account: AccountId(1), mailboxes: vec![INBOX], ..NewMessage::default() }).unwrap();
    let mut db = Database::in_memory().unwrap();

    assert!(matches!(db.save(&store.take_changes()), Err(Error::Sqlite(_))));
    assert_eq!(db.kept().unwrap(), Kept::default(), "not even the account that could be written");
}

#[test]
fn a_file_keeps_the_mail_between_runs() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail").join("mail.sqlite");
    let mut store = fixture::demo();
    let changes = store.take_changes();
    Database::open(&path).unwrap().save(&changes).unwrap();

    let db = Database::open(&path).unwrap();
    assert_eq!(db.kept().unwrap(), saved(&changes));
    let (id, body) = changes.bodies().next().unwrap();
    assert_eq!(db.body(id).unwrap().as_ref(), Some(body));
}

#[test]
fn what_is_known_of_a_messages_files_reads_back_as_it_was() {
    let mut store = store();
    let m = store
        .ingest(NewMessage {
            account: HOME,
            mailboxes: vec![INBOX],
            attachments: Attachments::Unlisted { files: true },
            ..NewMessage::default()
        })
        .unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().messages[0].1.attachments, Attachments::Unlisted { files: true });

    let file = Attachment { part: "2".to_owned(), name: "plan.pdf".to_owned(), ..Attachment::default() };
    store.read_files(m, vec![file.clone()]).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().messages[0].1.attachments, Attachments::Read(vec![file]));
}

#[test]
fn the_files_an_earlier_ore_read_are_known_only_as_listed() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = store();
    let m = add(&mut store, &[INBOX], "Plan");
    let listed = store.message(m).unwrap().attachments.listed().to_vec();
    store.read_files(m, listed.clone()).unwrap();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 33);

    let loaded = Database::open(&path).unwrap().kept().unwrap();
    assert_eq!(loaded.messages[0].1.attachments, Attachments::Listed(listed), "to be read again");
}

#[test]
fn a_file_from_before_files_were_kept_takes_them_once_opened() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = store();
    let m = add(&mut store, &[INBOX], "Plan");
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 2);

    let mut db = Database::open(&path).unwrap();
    let loaded = db.kept().unwrap();
    assert_eq!(loaded.messages[0].1.attachments.listed()[0].sent_as, None, "nobody knew");
    store.set_file(m, "2", Arc::from(&b"%PDF"[..])).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(written(&db, m, "2").as_deref(), Some(&b"%PDF"[..]));
}

#[test]
fn a_file_from_a_newer_ore_is_left_alone() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("mail.sqlite");
    Connection::open(&path).unwrap().pragma_update(None, "user_version", 99).unwrap();

    assert!(matches!(Database::open(&path), Err(Error::Newer(99))));
    let version: i64 =
        Connection::open(&path).unwrap().pragma_query_value(None, "user_version", |row| row.get(0)).unwrap();
    assert_eq!(version, 99, "untouched");
}

#[test]
fn a_file_holding_what_no_ore_writes_is_refused() {
    let mut db = Database::in_memory().unwrap();
    db.save(&store().take_changes()).unwrap();
    db.connection.execute("UPDATE account SET provider = 'pager'", []).unwrap();
    assert!(matches!(db.load(), Err(Error::Corrupt(_))));

    let mut db = Database::in_memory().unwrap();
    db.save(&store().take_changes()).unwrap();
    db.connection.execute("UPDATE mailbox SET path = 'cut short'", []).unwrap();
    assert!(matches!(db.load(), Err(Error::Corrupt(_))));
}

#[test]
fn what_belongs_to_no_message_is_refused() {
    let astray = [
        ("a filing", "filed", "(?1, 1)"),
        ("an address", "address", "(?1, 0, 0, '', 'nok@ore.example')"),
        ("a copy on a server", "server_copy (message, name, flags)", "(?1, 'INBOX/1', 0)"),
        ("a server's filing", "server_filed", "(?1, 1)"),
    ];
    for (what, table, row) in astray {
        for gone_is_newest in [false, true] {
            let mut store = store();
            let messages = [TRASH, TRASH].map(|mailbox| add(&mut store, &[mailbox], "Gone"));
            let gone = messages[usize::from(gone_is_newest)];
            apply(&mut store, Action::DeleteForever, gone);
            let mut db = Database::in_memory().unwrap();
            db.save(&store.take_changes()).unwrap();
            assert!(db.load().is_ok(), "as Ore writes it");
            db.connection.pragma_update(None, "foreign_keys", false).unwrap();
            db.connection.execute(&format!("INSERT INTO {table} VALUES {row}"), [gone.0 as i64]).unwrap();
            let refused = format!("{what} of {gone}, which isn't there", gone = gone.0);
            assert!(matches!(db.load(), Err(Error::Corrupt(why)) if why == refused), "{refused}");
        }
    }
}

#[test]
fn an_accounts_servers_read_back_as_they_were_saved() {
    let mut store = MailStore::new();
    store.add_account(imap_account(AccountId(1)), Vec::new()).unwrap();
    store.add_account(account(AccountId(2)), Vec::new()).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    // Saved again as it now stands, its servers are kept once, not twice.
    store.edit_account(AccountId(1), AccountEdit::Nickname("Home".to_owned())).unwrap();
    db.save(&store.take_changes()).unwrap();

    let restored = db.load().unwrap();
    assert_eq!(restored.accounts(), store.accounts());
    let rows: i64 = db.connection.query_row("SELECT count(*) FROM account_server", [], |row| row.get(0)).unwrap();
    assert_eq!(rows, 2, "its IMAP server and its SMTP server");
}

#[test]
fn servers_no_ore_writes_are_refused() {
    let broken = [
        "DELETE FROM account_server WHERE protocol = 'smtp'",
        "UPDATE account_server SET protocol = 'pop' WHERE protocol = 'smtp'",
        "UPDATE account_server SET port = 70000",
        "UPDATE account_server SET security = 'none'",
        "UPDATE account SET provider = 'gmail'",
        "UPDATE account SET provider = 'demo'",
    ];
    for breaking in broken {
        let mut store = MailStore::new();
        store.add_account(imap_account(HOME), Vec::new()).unwrap();
        let mut db = Database::in_memory().unwrap();
        db.save(&store.take_changes()).unwrap();
        db.connection.execute(breaking, []).unwrap();
        assert!(matches!(db.load(), Err(Error::Corrupt(_))), "{breaking}");
    }
}

#[test]
fn a_file_from_before_accounts_had_servers_takes_them_once_opened() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = store();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 8);

    let mut db = Database::open(&path).unwrap();
    assert_eq!(db.kept().unwrap().accounts[0].0, account(HOME));
    store.add_account(imap_account(AccountId(2)), Vec::new()).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.load().unwrap().accounts(), store.accounts());
}

/// A store with one account and its Drafts, and a draft to it from that account with `files`.
pub(crate) fn drafting(files: &[(&str, &[u8])]) -> (MailStore, Draft) {
    let mut store = MailStore::new();
    let mut account = account(HOME);
    account.signature = "Me".to_owned();
    store.add_account(account.clone(), vec![Mailbox::new(DRAFTS, HOME, MailboxRole::Drafts, "Drafts")]).unwrap();
    let pin =
        InlineImage { content_id: "pin@x".to_owned(), mime_type: "image/png".to_owned(), data: Arc::from(&b"png"[..]) };
    let enclosure = Enclosure {
        kind: Enclosed::Quote,
        head: "On Fri, Ploy wrote:".to_owned(),
        said: "Lunch?".to_owned(),
        html: Some("<p>Lunch? <img src=\"cid:pin@x\"></p>".to_owned()),
        images: vec![pin],
    };
    let prefill = Prefill { enclosure: Some(enclosure), ..Prefill::default() };
    let mut draft = Draft::start(DraftId::new("D-1"), &prefill, &account);
    draft.to = "Ploy <ploy@x.com>, bob".to_owned();
    draft.subject = "Re: Lunch".to_owned();
    draft.references = vec!["a@x".to_owned(), "b@x".to_owned()];
    draft.in_reply_to = Some("b@x".to_owned());
    draft.text.insert_str(0, "Noon works.");
    draft.formatting = Formatting {
        marks: vec![
            Marked { range: 0..4, mark: Mark::Bold },
            Marked { range: 5..10, mark: Mark::Link("https://x.com/a,b".to_owned()) },
        ],
        lines: vec![Line::Bullet(1)],
    };
    draft.pictures = vec![InlineImage {
        content_id: "ore_1_d1".to_owned(),
        mime_type: "image/png".to_owned(),
        data: Arc::from(&b"cat"[..]),
    }];
    let file = |(name, data): &(&str, &[u8])| OutgoingAttachment {
        name: (*name).to_owned(),
        mime_type: "text/plain".to_owned(),
        data: Arc::from(*data),
    };
    draft.files = files.iter().map(file).collect();
    draft.left_out = LeftOut { text: true, files: Missing::Named(vec!["menu.pdf".to_owned()]) };
    draft.maybe_sent_as = vec!["sent@x".to_owned()];
    (store, draft)
}

pub(crate) const DRAFTS: MailboxId = MailboxId(4);

#[test]
fn a_draft_reads_back_as_it_was_written_files_and_all() {
    let (mut store, draft) = drafting(&[("plan.txt", b"plan"), ("map.txt", b"map")]);
    let id = store.save_draft(draft.clone(), None, fixture::stamp(Timestamp::UNIX_EPOCH)).unwrap();
    let changes = store.take_changes();
    let mut db = Database::in_memory().unwrap();
    db.save(&changes).unwrap();
    let loaded = db.kept().unwrap();
    assert_eq!(loaded, saved(&changes));
    assert_eq!(loaded.drafts, [(id, draft)]);
    assert_eq!(db.body(id).unwrap().map(|b| b.plain), Some(store.draft(id).unwrap().plain()));
    let restored = db.load().unwrap();
    assert_eq!(restored.draft_message(&DraftId::new("D-1")), Some(id));
}

#[test]
fn a_drafts_files_keep_the_names_the_person_gave_them() {
    let long = format!("{}.pdf", "รายงานการประชุม".repeat(12));
    let (mut store, draft) = drafting(&[(".env", b"KEY=1"), (&long, b"minutes"), ("plan.txt", b"plan")]);
    let id = store.save_draft(draft.clone(), None, fixture::stamp(Timestamp::UNIX_EPOCH)).unwrap();
    let shown = store.message(id).unwrap().attachments.listed()[0].name.clone();
    assert_ne!(shown, ".env", "shown by a name that is safe to save under");
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().drafts, [(id, draft)], "sent once Ore opens again, they go as they are named");
}

#[test]
fn what_a_server_said_a_draft_says_reads_back() {
    let mut store = MailStore::new();
    let outlook = Account::new(HOME, Provider::Microsoft(Directory::Personal), "me1@home.example", "Me");
    store.add_account(outlook, Vec::new()).unwrap();
    let listing = [("Inbox", MailboxRole::Inbox), ("Drafts", MailboxRole::Drafts)];
    let listing = listing.map(|(name, role)| RemoteMailbox::new(remote(name), role, name));
    store.replace_mailboxes(HOME, listing.into()).unwrap();
    let (_, draft) = drafting(&[]);
    let id = store.save_draft(draft, None, fixture::stamp(Timestamp::UNIX_EPOCH)).unwrap();
    let listed = Header {
        flags: Flags::SEEN.union(Flags::DRAFT),
        draft_id: Some(DraftId::new("D-1")),
        version: Some(DraftVersion::new("CQAAABYA")),
        ..header("D1", "Drafts")
    };
    let mut save = store.claim_saves(HOME, Timestamp::MAX);
    store.answer_save(&save.remove(0), SaveOutcome::Saved(RemoteRef::new("D1").into()), Timestamp::UNIX_EPOCH);
    store.apply_changes(HOME, ChangeSet { upserts: vec![listed], ..ChangeSet::new(SyncScope::Account) }).unwrap();
    let copy = store.server_copy(id).unwrap();
    assert!(copy.wording.is_some() && copy.version.is_some());

    let changes = store.take_changes();
    let mut db = Database::in_memory().unwrap();
    db.save(&changes).unwrap();
    assert_eq!(db.kept().unwrap(), saved(&changes));
}

#[test]
fn a_draft_without_a_signature_ore_placed_reads_back_without_one() {
    let (mut store, mut draft) = drafting(&[]);
    draft.signature = None;
    let id = store.save_draft(draft.clone(), None, fixture::stamp(Timestamp::UNIX_EPOCH)).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().drafts, [(id, draft)]);
}

#[test]
fn a_draft_saved_again_keeps_only_the_files_it_still_has() {
    let (mut store, mut draft) = drafting(&[("plan.txt", b"plan"), ("map.txt", b"map")]);
    let id = store.save_draft(draft.clone(), None, fixture::stamp(Timestamp::UNIX_EPOCH)).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();

    draft.files.pop();
    draft.subject = "Re: Lunch on Friday".to_owned();
    store.save_draft(draft.clone(), None, fixture::stamp(Timestamp::UNIX_EPOCH)).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(rows(&db, "file", id), 1);
    assert_eq!(written(&db, id, "1").as_deref(), Some(&b"plan"[..]));
    assert_eq!(db.kept().unwrap().drafts, [(id, draft)]);
}

#[test]
fn a_draft_saved_again_keeps_the_pictures_set_in_it_and_no_others() {
    let (mut store, mut draft) = drafting(&[]);
    let id = store.save_draft(draft.clone(), None, fixture::stamp(Timestamp::UNIX_EPOCH)).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(rows(&db, "draft_picture", id), 1);

    let dog = InlineImage {
        content_id: "ore_2_d1".to_owned(),
        mime_type: "image/jpeg".to_owned(),
        data: Arc::from(&b"dog"[..]),
    };
    draft.pictures = vec![dog];
    store.save_draft(draft.clone(), None, fixture::stamp(Timestamp::UNIX_EPOCH)).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(rows(&db, "draft_picture", id), 1, "the one taken out is gone");
    assert_eq!(db.kept().unwrap().drafts, [(id, draft)]);
}

#[test]
fn a_discarded_draft_leaves_nothing_behind() {
    let (mut store, draft) = drafting(&[("plan.txt", b"plan")]);
    let id = store.save_draft(draft.clone(), None, fixture::stamp(Timestamp::UNIX_EPOCH)).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    store.discard_draft(&draft.id, None, fixture::DAY0);
    db.save(&store.take_changes()).unwrap();
    for table in ["draft", "file", "body", "draft_picture"] {
        assert_eq!(rows(&db, table, id), 0, "{table}");
    }
    assert!(db.kept().unwrap().messages.is_empty());
    assert!(db.kept().unwrap().drafts.is_empty());
}

#[test]
fn a_draft_whose_file_was_lost_opens_with_the_rest() {
    let (mut store, mut draft) = drafting(&[("plan.txt", b"plan"), ("map.txt", b"map")]);
    let id = store.save_draft(draft.clone(), None, fixture::stamp(Timestamp::UNIX_EPOCH)).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    db.connection.execute("DELETE FROM file WHERE message = ?1 AND part = '1'", [id.0 as i64]).unwrap();
    draft.files.remove(0);
    let saved = db.kept().unwrap();
    assert_eq!(saved.drafts, [(id, draft.clone())]);

    // Gone on with, it keeps the one that is left, though that one's place among them changed.
    let mut store = db.load().unwrap();
    assert_eq!(store.message(id).unwrap().attachments.listed().len(), 1, "it lists what it has");
    db.save(&store.take_changes()).unwrap();
    draft.text = "The map, then.".to_owned();
    store.save_draft(draft.clone(), None, fixture::stamp(Timestamp::UNIX_EPOCH)).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().drafts, [(id, draft)]);
}

/// Work, an account beside home's with a Drafts of its own.
fn with_work(store: &mut MailStore) -> Account {
    let work = account(AccountId(7));
    let drafts = Mailbox::new(MailboxId(70), work.id, MailboxRole::Drafts, "Drafts");
    store.add_account(work.clone(), vec![drafts]).unwrap();
    work
}

#[test]
fn a_draft_that_left_an_account_before_it_was_removed_keeps_its_files() {
    let (mut store, mut draft) = drafting(&[("plan.txt", b"plan")]);
    let work = with_work(&mut store);
    let stamp = fixture::stamp(Timestamp::UNIX_EPOCH);
    let id = store.save_draft(draft.clone(), None, stamp).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();

    draft.send_from(&work, &work.email);
    store.save_draft(draft.clone(), None, stamp).unwrap();
    store.remove_account(HOME).unwrap();
    db.save(&store.take_changes()).unwrap();
    let loaded = db.kept().unwrap();
    assert_eq!(loaded.accounts.len(), 1);
    assert_eq!(loaded.drafts, [(id, draft)], "its files among it");
}

#[test]
fn a_draft_gone_and_back_between_two_saves_is_written() {
    let (mut store, draft) = drafting(&[("plan.txt", b"plan")]);
    let stamp = fixture::stamp(Timestamp::UNIX_EPOCH);
    store.save_draft(draft.clone(), None, stamp).unwrap();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();

    // Sent and taken back while the disk couldn't be written: both come in one save.
    store.discard_draft(&draft.id, None, Timestamp::UNIX_EPOCH);
    let id = store.save_draft(draft.clone(), None, stamp).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().drafts, [(id, draft)]);
}

#[test]
fn drafts_kept_before_they_said_what_they_lack_lack_nothing_until_saved_again() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut store, mut draft) = drafting(&[("plan.txt", b"plan")]);
    draft.to = "Ploy <ploy@x.com>".to_owned();
    let filed = store.save_draft(draft.clone(), None, fixture::stamp(Timestamp::UNIX_EPOCH)).unwrap();
    let sent = Draft { id: DraftId::new("D-2"), ..draft.clone() };
    store.queue(sent.clone(), fixture::stamp(Timestamp::UNIX_EPOCH), Timestamp::UNIX_EPOCH).unwrap();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 40);

    let was = |draft: &Draft| Draft { left_out: LeftOut::default(), maybe_sent_as: Vec::new(), ..draft.clone() };
    let mut db = Database::open(&path).unwrap();
    let kept = db.kept().unwrap();
    assert_eq!(kept.drafts, [(filed, was(&draft))]);
    assert_eq!(kept.outbox.iter().map(|queued| &queued.draft).collect::<Vec<_>>(), [&was(&sent)]);
    store.save_draft(draft.clone(), None, fixture::stamp(Timestamp::UNIX_EPOCH)).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().drafts, [(filed, draft)]);
}

#[test]
fn a_file_from_before_drafts_were_kept_takes_them_once_opened() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut store, draft) = drafting(&[]);
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 3);

    let mut db = Database::open(&path).unwrap();
    assert!(db.kept().unwrap().drafts.is_empty());
    let id = store.save_draft(draft.clone(), None, fixture::stamp(Timestamp::UNIX_EPOCH)).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().drafts, [(id, draft)]);
}

pub(crate) fn remote(name: &str) -> RemoteMailboxId {
    RemoteMailboxId::new(name)
}

/// What HOME's server says of its message `name`, filed in `mailbox`.
pub(crate) fn header(name: &str, mailbox: &str) -> Header {
    Header {
        reference: RemoteRef::new(name),
        mailboxes: vec![remote(mailbox)],
        from: Address::new("Ploy", "ploy@example.com"),
        to: vec![Address::new("", "me1@home.example")],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: Vec::new(),
        subject: format!("Message {name}"),
        preview: format!("What {name} says"),
        received: Timestamp::from_second(1_796_428_800).unwrap(),
        flags: Flags::SEEN,
        message_id: Some(format!("<{name}@example.com>")),
        original_message_id: None,
        in_reply_to: None,
        references: Vec::new(),
        thread_hint: None,
        size: Some(4_286),
        attachments: Attachments::default(),
        draft_id: None,
        version: None,
        revised: false,
        list_id: None,
        category: ore_core::Category::Primary,
    }
}

/// One account as its server lists it, a message synced into its Inbox and one into a folder, each
/// scope read some way (the account up to the present, the folder not), and nothing taken from it
/// yet.
pub(crate) fn synced() -> MailStore {
    let mut store = MailStore::new();
    store.add_account(account(HOME), Vec::new()).unwrap();
    let listing = vec![
        RemoteMailbox::new(remote("INBOX"), MailboxRole::Inbox, "INBOX"),
        RemoteMailbox::new(remote("Trash"), MailboxRole::Trash, "Trash"),
        RemoteMailbox::nested(remote("Work/Projects"), vec!["Work".to_owned(), "Projects".to_owned()]),
        RemoteMailbox::nested(remote("Trash/Old"), vec!["Trash".to_owned(), "Old".to_owned()])
            .lying_in(Some(Discarded::Trash)),
    ];
    store.replace_mailboxes(HOME, listing).unwrap();
    let changes = ChangeSet {
        upserts: vec![header("1", "INBOX"), header("2", "Work/Projects")],
        cursor: Some(SyncCursor::new("A")),
        reached_end: true,
        ..ChangeSet::new(SyncScope::Account)
    };
    store.apply_changes(HOME, changes).unwrap();
    let folder = ChangeSet {
        cursor: Some(SyncCursor::new("P")),
        reading: Reading::On { more: true },
        ..ChangeSet::new(projects_scope())
    };
    store.apply_changes(HOME, folder).unwrap();
    store
}

/// Deletes `message` for good at `now`, thrown away first, as only what lies in Trash or Junk is.
pub(crate) fn delete_forever(store: &mut MailStore, message: MessageId, now: Timestamp) {
    for action in [Action::Trash, Action::DeleteForever] {
        store.apply(&MailIntent::one(action, message), now).unwrap();
    }
}

pub(crate) fn projects_scope() -> SyncScope {
    SyncScope::Mailbox(remote("Work/Projects"))
}

#[test]
fn what_a_server_holds_reads_back_as_it_was_saved() {
    let mut store = synced();
    let changes = store.take_changes();
    let mut db = Database::in_memory().unwrap();
    db.save(&changes).unwrap();

    let loaded = db.kept().unwrap();
    assert_eq!(loaded, saved(&changes));
    assert_eq!((loaded.servers.len(), loaded.progress.len()), (2, 2));
    let restored = db.load().unwrap();
    assert_eq!(restored.mailboxes(), store.mailboxes(), "each under the server's name for it");
    for scope in [SyncScope::Account, projects_scope(), SyncScope::Mailbox(remote("INBOX"))] {
        assert_eq!(restored.sync_state(HOME, &scope), store.sync_state(HOME, &scope), "{scope:?}");
    }
    for name in ["1", "2"] {
        let id = store.message_named(HOME, &RemoteRef::new(name)).unwrap();
        assert_eq!(restored.server_copy(id), store.server_copy(id));
    }
}

#[test]
fn what_a_server_no_longer_holds_leaves_nothing_behind() {
    let mut store = synced();
    let mut db = Database::in_memory().unwrap();
    db.save(&store.take_changes()).unwrap();
    let inbox = RemoteMailbox::new(remote("INBOX"), MailboxRole::Inbox, "INBOX");

    let gone = vec![RemoteRef::new("1"), RemoteRef::new("2")];
    let vanished = ChangeSet { vanished: gone, ..ChangeSet::new(SyncScope::Account) };
    store.apply_changes(HOME, vanished).unwrap();
    store.replace_mailboxes(HOME, vec![inbox]).unwrap();
    db.save(&store.take_changes()).unwrap();

    let loaded = db.kept().unwrap();
    assert!(loaded.messages.is_empty() && loaded.servers.is_empty());
    let account = Progress {
        cursor: Some(SyncCursor::new("A")),
        reached_end: true,
        read_to: Some(header("1", "INBOX").received),
        new_since: Some(header("1", "INBOX").received),
    };
    assert_eq!(loaded.progress, vec![(HOME, SyncScope::Account, account)], "the folder is read no more");
    for table in ["server_copy", "server_filed"] {
        assert_eq!(orphans(&db, table, "message"), 0, "{table}");
    }
}

#[test]
fn a_file_from_before_servers_were_kept_takes_them_once_opened() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = store();
    let m = add(&mut store, &[INBOX], "Plan");
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 5);

    let mut db = Database::open(&path).unwrap();
    let loaded = db.kept().unwrap();
    assert!(loaded.accounts[0].1.iter().all(|mailbox| mailbox.remote.is_none()), "known here alone");
    assert!(loaded.servers.is_empty() && loaded.progress.is_empty());
    store.replace_mailboxes(HOME, vec![RemoteMailbox::new(remote("INBOX"), MailboxRole::Inbox, "INBOX")]).unwrap();
    db.save(&store.take_changes()).unwrap();

    let restored = db.load().unwrap();
    let inbox = restored.mailbox_named(HOME, &remote("INBOX")).unwrap().id;
    assert_eq!(*restored.message(m).unwrap().mailboxes, [inbox], "mail known here alone moves along");
}

#[test]
fn a_file_from_before_scopes_were_known_read_up_to_the_present_takes_none_as_read_so() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = synced();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 9);

    let loaded = Database::open(&path).unwrap().kept().unwrap();
    assert_eq!(loaded.progress.len(), 2);
    for (_, scope, progress) in &loaded.progress {
        assert!(progress.cursor.is_some(), "{scope:?} read as far as it was");
        assert!(!progress.has_caught_up(), "{scope:?}: nothing already there passes for new mail");
    }
}

#[test]
fn a_file_from_before_ore_kept_since_when_mail_is_new_takes_its_newest_mail_for_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = synced();
    let on = |date: &str| date.parse::<Timestamp>().unwrap();
    let kept = Header { received: on("2020-01-01T09:00:00Z"), ..header("1", "INBOX") };
    let scheduled = Header { received: on("2999-01-01T09:00:00Z"), ..header("2", "INBOX") };
    store
        .apply_changes(HOME, ChangeSet { upserts: vec![kept, scheduled], ..ChangeSet::new(SyncScope::Account) })
        .unwrap();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 29);

    let loaded = Database::open(&path).unwrap().kept().unwrap();
    let new_since: Vec<_> = loaded.progress.iter().map(|(_, scope, read)| (scope, read.new_since)).collect();
    let account = (&SyncScope::Account, Some(on("2020-01-01T09:00:00Z")));
    assert_eq!(new_since, [account, (&projects_scope(), None)], "a scope never read to the present stays so");
}

#[test]
fn a_server_record_no_ore_writes_is_refused() {
    let corruptions = [
        "UPDATE sync_progress SET scope = 'folder:INBOX' WHERE scope = 'account'",
        "UPDATE server_copy SET flags = 128",
        "UPDATE server_copy SET name = (SELECT name FROM server_copy ORDER BY message LIMIT 1)",
    ];
    for corruption in corruptions {
        let mut db = Database::in_memory().unwrap();
        db.save(&synced().take_changes()).unwrap();
        db.connection.execute(corruption, []).unwrap();
        assert!(matches!(db.load(), Err(Error::Corrupt(_) | Error::Refused(_))), "{corruption}");
    }
}

#[test]
fn mail_from_before_sizes_were_kept_has_none_until_its_server_says() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    Database::open(&path).unwrap().save(&synced().take_changes()).unwrap();
    as_left_by(&path, 22);

    let loaded = Database::open(&path).unwrap().kept().unwrap();
    assert!(!loaded.messages.is_empty());
    assert!(loaded.messages.iter().all(|(_, message)| message.size.is_none()));
}

#[test]
fn an_accounts_filters_and_blocked_addresses_read_back_as_they_were_kept() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = store();
    let filter = Filter {
        criteria: Criteria::from("news@example.com"),
        actions: Actions { skip_inbox: true, label: Some(PROJECTS), ..Actions::default() },
    };
    store.edit_account(HOME, AccountEdit::Filters(vec![filter])).unwrap();
    store.edit_account(HOME, AccountEdit::Blocked(vec!["spam@example.com".to_owned()])).unwrap();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();

    let restored = Database::open(&path).unwrap().load().unwrap();
    assert_eq!(restored.accounts(), store.accounts());
    assert!(restored.account(HOME).unwrap().blocks("SPAM@example.com"));

    as_left_by(&path, 23);
    let loaded = Database::open(&path).unwrap().kept().unwrap();
    let (account, _) = &loaded.accounts[0];
    assert!(account.filters.is_empty() && account.blocked.is_empty(), "a file from before filters has none");
}

#[test]
fn the_senders_an_account_sorts_into_tabs_read_back_as_they_were_kept() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = store();
    let sorted = vec![ore_core::SortedSender { email: "news@example.com".to_owned(), category: Category::Primary }];
    store.edit_account(HOME, AccountEdit::Sorted(sorted.clone())).unwrap();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();

    let restored = Database::open(&path).unwrap().load().unwrap();
    assert_eq!(restored.account(HOME).unwrap().sorted, sorted);
}

#[test]
fn mail_from_before_tabs_is_sorted_as_ore_guesses_from_what_was_kept_of_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = store();
    let sent = |from: &str, subject: &str| NewMessage {
        account: HOME,
        mailboxes: vec![INBOX],
        from: Address::new("", from).into(),
        subject: subject.to_owned(),
        received: fixture::DAY0,
        // Sorted when it came, as Gmail sorts it: the file before tabs knew nothing of that.
        category: Category::Social,
        ..NewMessage::default()
    };
    let person = store.ingest(sent("ploy@example.com", "Lunch?")).unwrap();
    let deals = store.ingest(sent("news@shop.example", "Holiday sale")).unwrap();
    let receipt = store.ingest(sent("billing@power.example", "Your receipt for May")).unwrap();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    as_left_by(&path, 24);

    let loaded = Database::open(&path).unwrap().kept().unwrap();
    let category = |id: MessageId| loaded.messages.iter().find(|(m, _)| *m == id).unwrap().1.category;
    assert_eq!(category(person), Category::Primary);
    assert_eq!(category(deals), Category::Promotions);
    assert_eq!(category(receipt), Category::Updates);
    assert!(loaded.accounts[0].0.sorted.is_empty(), "no sender sorted yet");
}

#[test]
fn the_mailing_list_a_message_came_through_is_kept_and_unknown_of_mail_from_before() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = store();
    let post = NewMessage {
        account: HOME,
        mailboxes: vec![INBOX],
        received: fixture::DAY0,
        list_id: Some("Rust Users <rust-users.lists.example>".into()),
        ..NewMessage::default()
    };
    let post = store.ingest(post).unwrap();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    let list = || {
        let loaded = Database::open(&path).unwrap().kept().unwrap();
        loaded.messages.into_iter().find(|(id, _)| *id == post).unwrap().1.list_id
    };
    assert_eq!(list().as_deref(), Some("Rust Users <rust-users.lists.example>"));
    as_left_by(&path, 25);
    assert_eq!(list(), None);
}

#[test]
fn the_last_id_given_outlives_its_message_in_the_file() {
    let mut store = store();
    let mut db = Database::in_memory().unwrap();
    assert_eq!(db.kept().unwrap().last_message, None, "none was given yet");
    add(&mut store, &[INBOX], "Lunch");
    let gone = add(&mut store, &[TRASH], "Deck");
    db.save(&store.take_changes()).unwrap();
    apply(&mut store, Action::DeleteForever, gone);
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().last_message, Some(gone));
}

#[test]
fn the_last_id_given_outlives_its_mailbox_in_the_file() {
    let mut store = store();
    let mut db = Database::in_memory().unwrap();
    assert_eq!(db.kept().unwrap().last_mailbox, None, "none was given yet");
    db.save(&store.take_changes()).unwrap();
    store.remove_account(HOME).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert_eq!(db.kept().unwrap().last_mailbox, Some(PROJECTS));
}

#[test]
fn a_file_from_before_mailbox_ids_were_kept_goes_on_past_every_one_its_filters_name() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = store();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    let reopened = || {
        as_left_by(&path, 30);
        Database::open(&path).unwrap().kept().unwrap().last_mailbox
    };
    assert_eq!(reopened(), Some(PROJECTS), "by the mailboxes there are");

    let label = Some(MailboxId(40));
    let filter =
        Filter { criteria: Criteria::from("news@example.com"), actions: Actions { label, ..Actions::default() } };
    store.edit_account(HOME, AccountEdit::Filters(vec![filter])).unwrap();
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    assert_eq!(reopened(), label, "by one that went, which a filter names still");
}
