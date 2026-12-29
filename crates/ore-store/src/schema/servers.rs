//! The steps for what each account's server has of its mail, how far that has been read, and what the
//! server is asked: the changes made here, and the drafts on their way to it.

/// What each account's server holds: its names for its mailboxes and messages, where it files
/// each message and how it flags it, and how far each scope has been read. A name is the
/// provider's own, never read here; the store keeps each one a single message's or mailbox's.
pub(super) const V6: &str = "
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
pub(super) const V7: &str = "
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
pub(super) const V8: &str = "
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
pub(super) const V9: &str = "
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

/// The drafts written here that their servers refused to keep. Before, a refusal was let go of and
/// the draft only told of, so no file holds one.
pub(super) const V14: &str = "
-- Each draft written here whose latest save its server refused to keep (ore_core::Upload::Refused):
-- kept here as saved, waiting in the Outbox, until it is saved again or let go. A draft has an
-- upload row or a refused_draft row, never both.
CREATE TABLE refused_draft (
    message INTEGER PRIMARY KEY REFERENCES draft (message) ON DELETE CASCADE,
    -- Why, as the server said.
    why TEXT NOT NULL
) STRICT;
";

/// Since when what comes to each scope is new to it (ore_core's `Progress::new_since`), in place of
/// whether it had been read up to the present: NULL while it hasn't. One that had was so by the
/// newest mail kept, but for what is dated ahead, scheduled on its server: no mail before that,
/// found lacking, passes for new.
pub(super) const V30: &str = "
ALTER TABLE sync_progress ADD COLUMN new_since INTEGER;
UPDATE sync_progress SET new_since = coalesce(
    (SELECT max(received) FROM message
     WHERE message.account = sync_progress.account AND received <= unixepoch() * 1000000),
    0
) WHERE caught_up;
ALTER TABLE sync_progress DROP COLUMN caught_up;
";

/// The drafts written here whose uploads may have left a copy on their server that Ore wasn't told
/// of, kept until its server's Drafts has surely been read since. Of those before, only an upload
/// tried and yet to be answered is known to.
pub(super) const V33: &str = "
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

/// Which version of a draft its server changes in place each copy is (ore_core's
/// `ServerCopy::version`). NULL of all kept before: each is read again once its server next tells of
/// it, as it may have changed unseen.
pub(super) const V35: &str = "ALTER TABLE server_copy ADD COLUMN version TEXT;";

/// What there may be of each message in the outbox among the drafts on its server, where that sends the
/// drafts it keeps (ore_core's `Left`), and of those that left the outbox, until it is taken away
/// (`Leftover`). A large message an Ore before this sent through Outlook may have left one whose name
/// it didn't keep. One that Ore was sending as it closed, which it kept as such, may have gone besides.
pub(super) const V36: &str = "
-- What is there ('unnamed', 'spoiled' or 'ready', NULL for nothing), and its name on the server.
ALTER TABLE outbox ADD COLUMN left_as TEXT;
ALTER TABLE outbox ADD COLUMN left_name TEXT;
-- Of a message whose server is asked what became of it, how many answers didn't tell, and how often it
-- was asked since the last.
ALTER TABLE outbox ADD COLUMN looks INTEGER NOT NULL DEFAULT 0;
ALTER TABLE outbox ADD COLUMN asked INTEGER NOT NULL DEFAULT 0;
UPDATE outbox SET stage = 'unsent', error = 'Ore closed before the server answered.', maybe_sent = 1
WHERE stage = 'sending'
    AND account IN (SELECT id FROM account WHERE provider IN ('microsoft', 'microsoft-personal'));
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
pub(super) const V37: &str = "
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

/// Which folders of the person's own were thrown away with the mail in them, and whether they lie in Junk
/// or in Trash (ore_core's `Mailbox::within`): each server says as it next lists its mailboxes.
pub(super) const V38: &str = "
ALTER TABLE mailbox ADD COLUMN within TEXT;
";

/// What a server calls each message it holds is NULL while Ore doesn't know (ore_core's
/// `ServerCopy::reference`), and what is deleted for good here meanwhile is sought by what it says
/// (`SoughtDeletion`). An IMAP server calls a message by the mailbox it is in: one called by another than
/// it is filed in was moved, and what it is called since was never heard.
pub(super) const V40: &str = "
ALTER TABLE server_copy ADD COLUMN called TEXT;
UPDATE server_copy SET called = server_copy.name
WHERE NOT EXISTS (
    SELECT 1 FROM server_filed
        JOIN mailbox ON mailbox.id = server_filed.mailbox
        JOIN account ON account.id = mailbox.account
    WHERE server_filed.message = server_copy.message
        AND account.provider IN ('icloud', 'imap')
        AND substr(server_copy.name, 1, length(mailbox.remote) + 1) <> mailbox.remote || ':'
);
ALTER TABLE server_copy DROP COLUMN name;
ALTER TABLE server_copy RENAME COLUMN called TO name;

CREATE TABLE sought (
    -- The message it was here, and a mailbox it may be in there.
    message INTEGER NOT NULL,
    mailbox INTEGER NOT NULL REFERENCES mailbox (id) ON DELETE CASCADE,
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    -- What it is to be found by (ore_core::Likeness).
    likeness TEXT NOT NULL,
    -- What its server called it where it was being moved from, NULL once that was answered.
    was TEXT,
    since INTEGER NOT NULL,
    PRIMARY KEY (message, mailbox)
) STRICT, WITHOUT ROWID;
";

/// Since when all of each scope's mail is here (ore_core's `Progress::read_to`). NULL of all read
/// before: the next batch of older mail read says.
pub(super) const V42: &str = "ALTER TABLE sync_progress ADD COLUMN read_to INTEGER;";
