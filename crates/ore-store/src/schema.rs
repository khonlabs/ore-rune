//! The database's tables, and the steps that bring a file made by an older Ore up to them. A file
//! records how far it has come in SQLite's `user_version`; each step runs in the same transaction
//! as the record that it ran, so a file is always at one version or the next.

use rusqlite::Connection;

use crate::{Error, search};

mod categories;

/// A step that brings a file from one version to the next.
type Step = fn(&Connection) -> Result<(), Error>;

/// The steps, in order: step `n` takes a file from version `n` to `n + 1`.
const STEPS: &[Step] = &[
    |c| Ok(c.execute_batch(V1)?),
    v2,
    |c| Ok(c.execute_batch(V3)?),
    |c| Ok(c.execute_batch(V4)?),
    |c| Ok(c.execute_batch(V5)?),
    |c| Ok(c.execute_batch(V6)?),
    |c| Ok(c.execute_batch(V7)?),
    |c| Ok(c.execute_batch(V8)?),
    |c| Ok(c.execute_batch(V9)?),
    |c| Ok(c.execute_batch(V10)?),
    |c| Ok(c.execute_batch(V11)?),
    |c| Ok(c.execute_batch(V12)?),
    |c| Ok(c.execute_batch(V13)?),
    |c| Ok(c.execute_batch(V14)?),
    |c| Ok(c.execute_batch(V15)?),
    |c| Ok(c.execute_batch(V16)?),
    |c| Ok(c.execute_batch(V17)?),
    |c| Ok(c.execute_batch(V18)?),
    |c| Ok(c.execute_batch(V19)?),
    |c| Ok(c.execute_batch(V20)?),
    |c| Ok(c.execute_batch(V21)?),
    |c| Ok(c.execute_batch(V22)?),
    |c| Ok(c.execute_batch(V23)?),
    |c| Ok(c.execute_batch(V24)?),
    v25,
    |c| Ok(c.execute_batch(V26)?),
    // An Ore that was never released kept notes from this version on. A file it brought here has
    // them still, in a table nothing reads (`note`); no other file gets one.
    |_| Ok(()),
    |c| Ok(c.execute_batch(V28)?),
    |c| Ok(c.execute_batch(V29)?),
    |c| Ok(c.execute_batch(V30)?),
    |c| Ok(c.execute_batch(V31)?),
    |c| Ok(c.execute_batch(V32)?),
    |c| Ok(c.execute_batch(V33)?),
    |c| Ok(c.execute_batch(V34)?),
    |c| Ok(c.execute_batch(V35)?),
    |c| Ok(c.execute_batch(V36)?),
    |c| Ok(c.execute_batch(V37)?),
];

/// Every account, mailbox, message and body. What only follows from these (conversations, each
/// mailbox's list) is worked out again on load and never stored, so it can't go stale.
const V1: &str = "
CREATE TABLE account (
    id INTEGER PRIMARY KEY,
    -- Its place in the sidebar, from the top.
    position INTEGER NOT NULL,
    provider TEXT NOT NULL,
    organization TEXT NOT NULL,
    email TEXT NOT NULL,
    display_name TEXT NOT NULL,
    nickname TEXT NOT NULL,
    signature TEXT NOT NULL
) STRICT;

CREATE TABLE alias (
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    email TEXT NOT NULL,
    name TEXT NOT NULL,
    reply_to TEXT NOT NULL,
    is_own INTEGER NOT NULL,
    PRIMARY KEY (account, position)
) STRICT, WITHOUT ROWID;

CREATE TABLE mailbox (
    id INTEGER PRIMARY KEY,
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    name TEXT NOT NULL,
    -- Its parents' names and its own, as a list (codec::list).
    path TEXT NOT NULL
) STRICT;
CREATE INDEX mailbox_account ON mailbox (account);

CREATE TABLE message (
    id INTEGER PRIMARY KEY,
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    subject TEXT NOT NULL,
    preview TEXT NOT NULL,
    -- Microseconds since the Unix epoch.
    received INTEGER NOT NULL,
    flags INTEGER NOT NULL,
    message_id TEXT,
    in_reply_to TEXT,
    -- The References header, as a list (codec::list).
    refs TEXT NOT NULL,
    thread_hint TEXT
) STRICT;
CREATE INDEX message_account ON message (account);

-- The mailboxes each message is filed in.
CREATE TABLE filed (
    message INTEGER NOT NULL REFERENCES message (id) ON DELETE CASCADE,
    mailbox INTEGER NOT NULL REFERENCES mailbox (id) ON DELETE CASCADE,
    PRIMARY KEY (message, mailbox)
) STRICT, WITHOUT ROWID;
CREATE INDEX filed_mailbox ON filed (mailbox);

-- Each address of a message, by field (codec::Field) and place in it.
CREATE TABLE address (
    message INTEGER NOT NULL REFERENCES message (id) ON DELETE CASCADE,
    field INTEGER NOT NULL,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    email TEXT NOT NULL,
    PRIMARY KEY (message, field, position)
) STRICT, WITHOUT ROWID;
CREATE INDEX address_email ON address (email);

CREATE TABLE attachment (
    message INTEGER NOT NULL REFERENCES message (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    part TEXT NOT NULL,
    name TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size INTEGER NOT NULL,
    content_id TEXT,
    inline INTEGER NOT NULL,
    PRIMARY KEY (message, position)
) STRICT, WITHOUT ROWID;

CREATE TABLE body (
    message INTEGER PRIMARY KEY REFERENCES message (id) ON DELETE CASCADE,
    text TEXT,
    html TEXT,
    plain TEXT NOT NULL
) STRICT;

-- The pictures a body's page shows from among the message's own parts.
CREATE TABLE inline_image (
    message INTEGER NOT NULL REFERENCES body (message) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    content_id TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY (message, position)
) STRICT, WITHOUT ROWID;
";

/// What search reads of each message, its body's plain text or its preview until the body comes,
/// held as ore-core's `IndexText` puts it (`search.rs`), with each message's id as its rowid.
const V2: &str = "
-- Its words, split and folded by Ore and only split at spaces here. The index alone is kept, not
-- the words: whatever needs the text reads it from the message or its body.
CREATE VIRTUAL TABLE search_words USING fts5 (words, content = '', contentless_delete = 1, tokenize = 'ascii');

-- Its Thai, by every three characters, so Thai is found inside a word too. The Thai is kept, for
-- a word of one or two characters, shorter than the index reaches, to be read for.
CREATE VIRTUAL TABLE search_thai USING fts5 (thai, tokenize = 'trigram');
";

/// What a file was sent as, and the files themselves.
const V3: &str = "
-- The name as its sender wrote it, spelled out, where cleaning changed it.
ALTER TABLE attachment ADD COLUMN sent_as TEXT;

-- The bytes of a message's files, by their part in it: read when the person opens or saves one,
-- a little at a time. A table with rowids, so a large file is kept apart from the index.
CREATE TABLE file (
    message INTEGER NOT NULL REFERENCES message (id) ON DELETE CASCADE,
    part TEXT NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY (message, part)
) STRICT;
";

/// Drafts written here, each beside the message it is filed as in Drafts: what the person typed,
/// for the composer to take up again. The message holds its account, its body its text's twin,
/// and its files' bytes are the message's.
const V4: &str = "
CREATE TABLE draft (
    message INTEGER PRIMARY KEY REFERENCES message (id) ON DELETE CASCADE,
    -- Its id everywhere it is copied (ore_core::DraftId).
    id TEXT NOT NULL UNIQUE,
    sender TEXT NOT NULL,
    -- The address fields as typed.
    recipients_to TEXT NOT NULL,
    recipients_cc TEXT NOT NULL,
    recipients_bcc TEXT NOT NULL,
    subject TEXT NOT NULL,
    text TEXT NOT NULL,
    in_reply_to TEXT,
    -- The conversation it continues, as a list (codec::list).
    refs TEXT NOT NULL,
    -- The signature Ore placed, and how many bytes of the text follow it; both NULL in a draft Ore
    -- didn't start, taken up from elsewhere.
    signature TEXT,
    signature_after INTEGER,
    CHECK ((signature IS NULL) = (signature_after IS NULL))
) STRICT;
";

/// The messages sent and not yet gone. A message leaves Drafts when it is sent, so each keeps its
/// own copy of what it says, its files' bytes included, until it has gone: it never changes after,
/// but for where it stands.
const V5: &str = "
CREATE TABLE outbox (
    id INTEGER PRIMARY KEY,
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    -- The message as the person wrote it, as a draft holds it.
    draft TEXT NOT NULL,
    sender TEXT NOT NULL,
    recipients_to TEXT NOT NULL,
    recipients_cc TEXT NOT NULL,
    recipients_bcc TEXT NOT NULL,
    subject TEXT NOT NULL,
    text TEXT NOT NULL,
    in_reply_to TEXT,
    refs TEXT NOT NULL,
    signature TEXT,
    signature_after INTEGER,
    -- When it was sent, and the number its Message-ID is made from as 32 hex digits: every try
    -- sends the same bytes.
    sent INTEGER NOT NULL,
    stamp TEXT NOT NULL,
    -- Where it stands (outbox::Columns): when it moves on by the clock, the tries made, the last
    -- one's answer, and whether it may have arrived. Gone, with its copy for Sent yet to be filed
    -- on its server, it stands as that copy: due from, or asked for at, `due`.
    stage TEXT NOT NULL,
    due INTEGER,
    tries INTEGER NOT NULL,
    error TEXT,
    maybe_sent INTEGER NOT NULL,
    CHECK ((signature IS NULL) = (signature_after IS NULL))
) STRICT;
CREATE INDEX outbox_account ON outbox (account);

-- Its files, written once with it.
CREATE TABLE outbox_file (
    message INTEGER NOT NULL REFERENCES outbox (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY (message, position)
) STRICT;
";

/// What each account's server holds: its names for its mailboxes and messages, where it files
/// each message and how it flags it, and how far each scope has been read. A name is the
/// provider's own, never read here; the store keeps each one a single message's or mailbox's.
const V6: &str = "
-- The server's name for each mailbox it listed; NULL for one known here alone.
ALTER TABLE mailbox ADD COLUMN remote TEXT;

-- Each synced message's copy on its server: its name there, and how the server last said it is
-- flagged.
CREATE TABLE server_copy (
    message INTEGER PRIMARY KEY REFERENCES message (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    flags INTEGER NOT NULL
) STRICT;

-- The mailboxes the server last said each synced message is filed in.
CREATE TABLE server_filed (
    message INTEGER NOT NULL REFERENCES server_copy (message) ON DELETE CASCADE,
    mailbox INTEGER NOT NULL REFERENCES mailbox (id) ON DELETE CASCADE,
    PRIMARY KEY (message, mailbox)
) STRICT, WITHOUT ROWID;
CREATE INDEX server_filed_mailbox ON server_filed (mailbox);

-- How far each scope of an account's server has been read.
CREATE TABLE sync_progress (
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    -- The whole account, or one of its mailboxes by the server's name for it (codec::scope).
    scope TEXT NOT NULL,
    -- The provider's bookmark; NULL before the first.
    cursor TEXT,
    reached_end INTEGER NOT NULL,
    PRIMARY KEY (account, scope)
) STRICT, WITHOUT ROWID;
";

/// What each server is yet to be asked: each synced message's change, when each was last changed
/// beyond it, and the messages deleted for good that their servers are yet to delete.
const V7: &str = "
-- The change each synced message's server is being asked to make (ore_core::request).
CREATE TABLE request (
    message INTEGER PRIMARY KEY REFERENCES server_copy (message) ON DELETE CASCADE,
    set_flags INTEGER NOT NULL,
    clear_flags INTEGER NOT NULL,
    -- How it files the message: 'to' (into its 'in' mailboxes alone), 'labels' (its 'in' put on,
    -- its 'out' taken off), or NULL for nowhere new.
    refile TEXT,
    -- 'due' from `at` on, or 'asked' at `at`; `tries` asked so far.
    stage TEXT NOT NULL,
    at INTEGER NOT NULL,
    tries INTEGER NOT NULL
) STRICT;

-- The mailboxes each request files its message in ('in') or out of ('out').
CREATE TABLE request_mailbox (
    message INTEGER NOT NULL REFERENCES request (message) ON DELETE CASCADE,
    mailbox INTEGER NOT NULL REFERENCES mailbox (id) ON DELETE CASCADE,
    side TEXT NOT NULL,
    PRIMARY KEY (message, mailbox)
) STRICT, WITHOUT ROWID;
CREATE INDEX request_mailbox_mailbox ON request_mailbox (mailbox);

-- When each synced message was last changed here beyond what its server has been asked.
CREATE TABLE waiting (
    message INTEGER PRIMARY KEY REFERENCES server_copy (message) ON DELETE CASCADE,
    since INTEGER NOT NULL
) STRICT;

-- The messages deleted for good here that their servers are yet to delete, by their names there.
CREATE TABLE doomed (
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    stage TEXT NOT NULL,
    at INTEGER NOT NULL,
    tries INTEGER NOT NULL,
    PRIMARY KEY (account, name)
) STRICT, WITHOUT ROWID;
";

/// What each server is yet to have of the drafts written here: where uploading each one's latest
/// save stands.
const V8: &str = "
-- Each draft written here whose latest save its server lacks (ore_core::upload).
CREATE TABLE upload (
    message INTEGER PRIMARY KEY REFERENCES draft (message) ON DELETE CASCADE,
    -- The latest save's stamp: when it was saved, and the number its copy's Message-ID is made
    -- from, as 32 hex digits.
    saved INTEGER NOT NULL,
    stamp TEXT NOT NULL,
    -- As a request's.
    stage TEXT NOT NULL,
    at INTEGER NOT NULL,
    tries INTEGER NOT NULL
) STRICT;
";

/// Where each account that keeps its mail on IMAP signs in. No Ore before could add such an
/// account, so no file holds one without its servers.
const V9: &str = "
-- The servers of each iCloud and IMAP account (ore_core::Servers): the IMAP server its mail is
-- kept on, and the SMTP server it is sent through.
CREATE TABLE account_server (
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    -- 'imap' or 'smtp'.
    protocol TEXT NOT NULL,
    host TEXT NOT NULL,
    port INTEGER NOT NULL,
    -- How its connection is made private: 'tls' or 'starttls'.
    security TEXT NOT NULL,
    -- The name the account signs in with.
    username TEXT NOT NULL,
    PRIMARY KEY (account, protocol)
) STRICT, WITHOUT ROWID;
";

/// Whether each scope has been read up to the present, so that what is read after arrived. A
/// scope read before is taken as not, so that nothing already there passes for new mail: the next
/// pass to read it to the end makes it so.
const V10: &str = "
ALTER TABLE sync_progress ADD COLUMN caught_up INTEGER NOT NULL DEFAULT 0;
";

/// What Ore learned of the logos of the domains people write from: not mail, but kept beside it
/// so a later run doesn't ask the web again.
const V11: &str = "
-- Each web domain's logo (ore_core::avatar::Kept): its picture as the web gave it, or none when
-- the domain had none Ore could use, and when the web was last asked, in microseconds.
CREATE TABLE logo (
    domain TEXT PRIMARY KEY,
    image BLOB,
    checked INTEGER NOT NULL
) STRICT;
";

/// Messages whose server lists none of their files until they are read whole (Microsoft Graph).
/// Every message before was listed.
const V12: &str = "
-- Whether a message carries files, 0 or 1, while its files aren't listed (ore_core::Attachments);
-- none once they are, in attachment.
ALTER TABLE message ADD COLUMN unlisted_files INTEGER;
";

/// Each account's calendars and their events, as their services last gave them, and the changes
/// made here on their way to those services (ore_calendar::store). What only follows from these,
/// each calendar and event as shown, is worked out again on load. A record's parts the database
/// never looks into are one JSON column (calendar/json.rs); its keys, and what a key or a cascade
/// needs, are columns of their own. A calendar account is the mail account of the same id, but
/// kept apart from it: calendars read again from their services when what is kept of them can't
/// be read, without the mail.
const V13: &str = "
-- What is kept of an account beside its calendars (ore_calendar::store::CalendarAccount).
CREATE TABLE calendar_account (
    account INTEGER PRIMARY KEY,
    -- Its colours (ore_calendar::calendar::Palette), as JSON.
    palette TEXT NOT NULL,
    default_event_minutes INTEGER NOT NULL,
    reminds_answered_only INTEGER NOT NULL,
    adds_calls INTEGER NOT NULL,
    -- The kinds of event its service refused to make, as a list (codec::list).
    unsupported TEXT NOT NULL,
    -- Where the next read of its calendar list starts; NULL to read it whole.
    list_token TEXT
) STRICT;

-- Each calendar in an account's list (ore_calendar::calendar::Calendar), and how far its events
-- have been read: 'unread', 'glimpsed', 'read' (on from `listing_token`) or 'rereading' (whole,
-- from `listing_since` on, in microseconds).
CREATE TABLE calendar (
    id INTEGER PRIMARY KEY,
    account INTEGER NOT NULL,
    -- All of it but its id and account, as JSON.
    body TEXT NOT NULL,
    listing TEXT NOT NULL,
    listing_token TEXT,
    listing_since INTEGER
) STRICT;

-- Each event row as its service last gave it (ore_calendar::event::Event), by its id there: a
-- single event or a series under its own, an instance of a series under the series' and where the
-- instance begins by the series' rule ('day:<date>' or 'at:<moment>'), '' for none.
CREATE TABLE calendar_event (
    calendar INTEGER NOT NULL REFERENCES calendar (id) ON DELETE CASCADE,
    event TEXT NOT NULL,
    instance TEXT NOT NULL,
    -- All of the row, as JSON.
    body TEXT NOT NULL,
    PRIMARY KEY (calendar, event, instance)
) STRICT, WITHOUT ROWID;

-- Each change on its way to a calendar's service (ore_calendar::request::Request): 'due' from `at`
-- on, 'asked' at `at`, or 'failed' for `reason`; asked `asked` times, `troubles` of them in vain.
CREATE TABLE calendar_request (
    id INTEGER PRIMARY KEY,
    calendar INTEGER NOT NULL REFERENCES calendar (id) ON DELETE CASCADE,
    -- What it does (ore_calendar::request::Work), as JSON.
    work TEXT NOT NULL,
    notify INTEGER NOT NULL,
    reached INTEGER NOT NULL,
    stage TEXT NOT NULL,
    at INTEGER,
    asked INTEGER NOT NULL,
    troubles INTEGER NOT NULL,
    reason TEXT
) STRICT;
CREATE INDEX calendar_request_calendar ON calendar_request (calendar);
";

/// The drafts written here that their servers refused to keep. Before, a refusal was let go of and
/// the draft only told of, so no file holds one.
const V14: &str = "
-- Each draft written here whose latest save its server refused to keep (ore_core::Upload::Refused):
-- kept here as saved, waiting in the Outbox, until it is saved again or let go. A draft has an
-- upload row or a refused_draft row, never both.
CREATE TABLE refused_draft (
    message INTEGER PRIMARY KEY REFERENCES draft (message) ON DELETE CASCADE,
    -- Why, as the server said.
    why TEXT NOT NULL
) STRICT;
";

/// The accounts not here whose secret the system's credential store may still keep.
const V15: &str = "
-- Each account removed, or signed in to and never added, whose secret is still to forget
-- (ore_core::MailStore::secrets_to_forget). It has no account row, so none to refer to.
CREATE TABLE secret_to_forget (account INTEGER PRIMARY KEY) STRICT;
-- A scrub is owed (ore_store::scrub): an account was removed, and what the file kept of its mail
-- is yet to be cleared. One row or none, written with the removal and taken by the scrub.
CREATE TABLE scrub_due (due INTEGER PRIMARY KEY CHECK (due = 1)) STRICT;
";

/// The person's chats with the assistant (ore_ai::KeptChat): not mail, but kept beside the mail
/// they are about.
const V16: &str = "
-- Each chat something was answered in: the mail it reads, the numbers its answers cite messages
-- by, and what was asked and answered, as JSON (chats.rs).
CREATE TABLE chat (
    id INTEGER PRIMARY KEY,
    kept TEXT NOT NULL
) STRICT;
-- The accounts whose mail a chat read. Its answers may say what that mail says, so the chat is
-- deleted in the save that removes any of them; the account's own row may be yet to be written,
-- so it is no reference.
CREATE TABLE chat_account (
    chat INTEGER NOT NULL REFERENCES chat (id) ON DELETE CASCADE,
    account INTEGER NOT NULL,
    PRIMARY KEY (chat, account)
) STRICT, WITHOUT ROWID;
CREATE INDEX chat_account_by_account ON chat_account (account);
";

/// Snoozed mail (ore_core's store::snoozing): known on this computer alone.
const V17: &str = "
-- When each snoozed message comes back to its inbox.
CREATE TABLE snooze (
    message INTEGER PRIMARY KEY REFERENCES message (id) ON DELETE CASCADE,
    until INTEGER NOT NULL
) STRICT;
";

/// How to leave the list a message came from (ore_core's Unsubscribe), read with its body: the
/// kind of way (`one-click`, `mail`, `page`) and its address, both or neither.
const V18: &str = "
ALTER TABLE body ADD COLUMN unsubscribe_by TEXT;
ALTER TABLE body ADD COLUMN unsubscribe TEXT;
";

/// Muted conversations (ore_core's store::muting): known on this computer alone.
const V19: &str = "
-- Each message muted with its conversation.
CREATE TABLE mute (
    message INTEGER PRIMARY KEY REFERENCES message (id) ON DELETE CASCADE
) STRICT;
";

/// The message an answer encloses as it was written (ore_core's Enclosure), kept with the draft
/// answering it and with the message in the outbox: its kind, what introduces it, what it says and
/// its HTML as a list (codec::list, enclosures::column), NULL for none; and the pictures its HTML
/// shows, written once with the row holding them.
const V20: &str = "
ALTER TABLE draft ADD COLUMN enclosure TEXT;
ALTER TABLE outbox ADD COLUMN enclosure TEXT;

CREATE TABLE draft_image (
    message INTEGER NOT NULL REFERENCES draft (message) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    -- Bare and in lowercase, as its HTML's cid: addresses name it.
    content_id TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY (message, position)
) STRICT;

CREATE TABLE outbox_image (
    message INTEGER NOT NULL REFERENCES outbox (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    content_id TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY (message, position)
) STRICT;
";

/// How the person formatted a draft's text (ore_core's Formatting), kept with the draft and with
/// the message in the outbox: what each line is and each mark, as a list (formattings::column),
/// NULL for text formatted in no way.
const V21: &str = "
ALTER TABLE draft ADD COLUMN formatting TEXT;
ALTER TABLE outbox ADD COLUMN formatting TEXT;
";

/// The pictures the person set in a draft's text (ore_core's Draft::pictures), by Content-ID, kept
/// with the draft and with the message in the outbox (pictures.rs). A picture never changes under
/// its id, so each is written once and taken away once the draft no longer holds it.
const V22: &str = "
CREATE TABLE draft_picture (
    message INTEGER NOT NULL REFERENCES draft (message) ON DELETE CASCADE,
    -- Bare and in lowercase, as the draft's formatting names it.
    content_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    mime_type TEXT NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY (message, content_id)
) STRICT;

CREATE TABLE outbox_picture (
    message INTEGER NOT NULL REFERENCES outbox (id) ON DELETE CASCADE,
    content_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    mime_type TEXT NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY (message, content_id)
) STRICT;
";

/// How many bytes each message takes on its server (ore_core's Message::size, for `larger:` and
/// `smaller:`), NULL where the server doesn't say or the message came before Ore kept it.
const V23: &str = "
ALTER TABLE message ADD COLUMN size INTEGER;
";

/// Each account's filters and blocked addresses (ore_core's Account::filters and Account::blocked,
/// filters.rs): a JSON list, and a list.
const V24: &str = "
ALTER TABLE account ADD COLUMN filters TEXT NOT NULL DEFAULT '[]';
ALTER TABLE account ADD COLUMN blocked TEXT NOT NULL DEFAULT '';
";

/// The tab of the Inbox each message came in for (ore_core's Message::category, by its tag), and the
/// senders the person sorted into one, with their account (ore_core's Account::sorted, sorted.rs).
const V25: &str = "
ALTER TABLE message ADD COLUMN category TEXT NOT NULL DEFAULT 'primary';
ALTER TABLE account ADD COLUMN sorted TEXT NOT NULL DEFAULT '[]';
";

/// The mailing list each message came through (ore_core's Message::list_id); NULL for one that came
/// through none, or that was kept before, until its server lists it again.
const V26: &str = "ALTER TABLE message ADD COLUMN list_id TEXT;";

/// The last id a message was given (ore_core's `Saved::last_message`), kept once its message is gone
/// so that none is given again. The mail there is says how far they had come, and so do the chats,
/// which may name mail deleted since; one that can't be read says nothing here, and is let go of
/// where the chats are read.
const V28: &str = "
CREATE TABLE last_message (
    only INTEGER PRIMARY KEY CHECK (only = 1),
    id INTEGER NOT NULL
) STRICT;
INSERT INTO last_message (only, id)
SELECT 1, max(id) FROM (
    SELECT id FROM message
    UNION ALL
    SELECT named.value FROM chat, json_tree(CASE WHEN json_valid(chat.kept) THEN chat.kept END) AS named
    WHERE named.type = 'integer'
        AND (named.key = 'message' OR named.path = '$.numbers' OR named.path LIKE '%.messages')
)
HAVING max(id) IS NOT NULL;
";

/// What each draft and each message sent needs to go on as it was: the message a copy yet to be
/// filed in Sent stands here as (ore_core's `SentCopy::filed_as`), what a server says a draft it
/// changes in place says (`ServerCopy::wording`), and the name the person's file has, where the one
/// its attachment shows was cleaned (NULL where it is the same). NULL of all kept before.
const V29: &str = "
ALTER TABLE outbox ADD COLUMN filed_as INTEGER;
ALTER TABLE server_copy ADD COLUMN wording TEXT;
ALTER TABLE attachment ADD COLUMN given_name TEXT;
";

/// Since when what comes to each scope is new to it (ore_core's `Progress::new_since`), in place of
/// whether it had been read up to the present: NULL while it hasn't. One that had was so by the
/// newest mail kept, but for what is dated ahead, scheduled on its server: no mail before that,
/// found lacking, passes for new.
const V30: &str = "
ALTER TABLE sync_progress ADD COLUMN new_since INTEGER;
UPDATE sync_progress SET new_since = coalesce(
    (SELECT max(received) FROM message
     WHERE message.account = sync_progress.account AND received <= unixepoch() * 1000000),
    0
) WHERE caught_up;
ALTER TABLE sync_progress DROP COLUMN caught_up;
";

/// The last id a mailbox was given (ore_core's `Saved::last_mailbox`), kept once its mailbox is gone
/// so that none is given again: a filter naming a label that went would file mail under the next one
/// made. The mailboxes there are say how far they had come, and so do the filters.
const V31: &str = "
CREATE TABLE last_mailbox (
    only INTEGER PRIMARY KEY CHECK (only = 1),
    id INTEGER NOT NULL
) STRICT;
INSERT INTO last_mailbox (only, id)
SELECT 1, max(id) FROM (
    SELECT id FROM mailbox
    UNION ALL
    SELECT named.value FROM account, json_tree(account.filters) AS named
    WHERE named.key = 'label' AND named.type = 'integer'
)
HAVING max(id) IS NOT NULL;
";

/// What the person did to each conversation whole, to be done to what its server has of it that Ore
/// lacks (ore_core's Deed, deeds.rs).
const V32: &str = "
CREATE TABLE deed (
    id INTEGER PRIMARY KEY,
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    -- The message it was done to, which may go before its conversation does.
    message INTEGER NOT NULL,
    action TEXT NOT NULL,
    -- What had been seen of the conversation: when, when the newest message of it from someone else
    -- had come, and the Message-IDs of those that were here, as a list (codec::list).
    at INTEGER NOT NULL,
    newest INTEGER,
    held TEXT NOT NULL
) STRICT;
CREATE INDEX deed_account ON deed (account);
";

/// The drafts written here whose uploads may have left a copy on their server that Ore wasn't told
/// of, kept until its server's Drafts has surely been read since. Of those before, only an upload
/// tried and yet to be answered is known to.
const V33: &str = "
CREATE TABLE stray (
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    -- The draft's id, which its copies carry (ore_core::DraftId).
    draft TEXT NOT NULL,
    -- When the last upload of it that may have left one went.
    since INTEGER NOT NULL,
    PRIMARY KEY (account, draft)
) STRICT, WITHOUT ROWID;
INSERT INTO stray (account, draft, since)
SELECT message.account, draft.id, upload.at
FROM upload JOIN draft ON draft.message = upload.message JOIN message ON message.id = upload.message
WHERE upload.tries > 0;
";

/// Whether each message's files are as the message itself has them (ore_core's `Attachments::Read`).
/// None is of those kept before, which came as their servers listed them, or as an Ore read them that
/// lost some: each is read again as it is next opened. A later step that sets it back to 0 has every
/// message read again by an Ore that makes more of them.
const V34: &str = "ALTER TABLE message ADD COLUMN files_read INTEGER NOT NULL DEFAULT 0;";

/// Which version of a draft its server changes in place each copy is (ore_core's
/// `ServerCopy::version`). NULL of all kept before: each is read again once its server next tells of
/// it, as it may have changed unseen.
const V35: &str = "ALTER TABLE server_copy ADD COLUMN version TEXT;";

/// What there may be of each message in the outbox among the drafts on its server, where that sends the
/// drafts it keeps (ore_core's `Left`), and of those that left the outbox, until it is taken away
/// (`Leftover`). A large message an Ore before this sent through Outlook may have left one whose name
/// it didn't keep.
const V36: &str = "
-- What is there ('unnamed', 'spoiled' or 'ready', NULL for nothing), and its name on the server.
ALTER TABLE outbox ADD COLUMN left_as TEXT;
ALTER TABLE outbox ADD COLUMN left_name TEXT;
-- Of a message whose server is asked what became of it, how many answers didn't tell, and how often it
-- was asked since the last.
ALTER TABLE outbox ADD COLUMN looks INTEGER NOT NULL DEFAULT 0;
ALTER TABLE outbox ADD COLUMN asked INTEGER NOT NULL DEFAULT 0;
UPDATE outbox SET left_as = 'unnamed'
WHERE stage IN ('retrying', 'unsent')
    AND account IN (SELECT id FROM account WHERE provider IN ('microsoft', 'microsoft-personal'));

CREATE TABLE leftover (
    -- The id the message had in the outbox.
    id INTEGER PRIMARY KEY,
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    message_id TEXT NOT NULL,
    left_as TEXT NOT NULL,
    left_name TEXT,
    stage TEXT NOT NULL,
    at INTEGER NOT NULL,
    tries INTEGER NOT NULL
) STRICT;
CREATE INDEX leftover_account ON leftover (account);
";

/// Which of what is gone from here for good are copies of drafts Ore lets go of, and in which version it
/// last knew each (ore_core's `Deletion::LettingGo`): those before are deleted as the person's own
/// deletions are. And each try at an upload that may have left one, by the Message-ID its copy went with
/// (ore_core's `UploadTry`), where a draft had one row for all: '' for those.
const V37: &str = "
ALTER TABLE doomed ADD COLUMN draft_copy INTEGER NOT NULL DEFAULT 0;
ALTER TABLE doomed ADD COLUMN version TEXT;
CREATE TABLE upload_try (
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    draft TEXT NOT NULL,
    message_id TEXT NOT NULL,
    since INTEGER NOT NULL,
    PRIMARY KEY (account, draft, message_id)
) STRICT, WITHOUT ROWID;
INSERT INTO upload_try (account, draft, message_id, since) SELECT account, draft, '', since FROM stray;
DROP TABLE stray;
ALTER TABLE upload_try RENAME TO stray;
";

/// The indexes search finds bodies' words in, filled from the mail already there.
fn v2(connection: &Connection) -> Result<(), Error> {
    connection.execute_batch(V2)?;
    search::index_all(connection)
}

/// Each message's category, where mail kept before has one.
fn v25(connection: &Connection) -> Result<(), Error> {
    connection.execute_batch(V25)?;
    categories::guess_all(connection)
}

/// Brings the database up to the last step's version, refusing a file a newer Ore made: this one
/// would misread what it doesn't know.
pub(crate) fn migrate(connection: &mut Connection) -> Result<(), Error> {
    let tx = connection.transaction()?;
    let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let done = usize::try_from(version).map_err(|_| Error::Corrupt(format!("schema version {version}")))?;
    if done > STEPS.len() {
        return Err(Error::Newer(version));
    }
    for (step, run) in STEPS.iter().enumerate().skip(done) {
        run(&tx)?;
        tx.pragma_update(None, "user_version", step as i64 + 1)?;
    }
    tx.commit()?;
    Ok(())
}
