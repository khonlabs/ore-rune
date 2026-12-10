use ore_core::{MailboxRole, RemoteMailboxId, ServerError, SyncScope, SyncState};
use ore_mime::builder::{self, Purpose};

use super::GmailImapTransport;
use crate::demo::tests::draft_save;
use crate::imap::testing::{PASSWORD, TestServer, keeping};
use crate::smtp::testing::TestSmtp;
use crate::{Session, Transport};

#[test]
fn the_mailboxes_are_gmails_folders_each_label_one() {
    let server = TestServer::gmail();
    server.add_label("Work");
    server.add_label("Work/Projects");
    let listed = server.gmail_session().mailboxes().unwrap();
    let roles: Vec<(&str, MailboxRole)> = listed.iter().map(|mailbox| (mailbox.id.as_str(), mailbox.role)).collect();
    assert_eq!(
        roles,
        [
            ("INBOX", MailboxRole::Inbox),
            ("[Gmail]/All Mail", MailboxRole::AllMail),
            ("[Gmail]/Drafts", MailboxRole::Drafts),
            ("[Gmail]/Important", MailboxRole::Important),
            ("[Gmail]/Sent Mail", MailboxRole::Sent),
            ("[Gmail]/Spam", MailboxRole::Junk),
            ("[Gmail]/Starred", MailboxRole::Flagged),
            ("[Gmail]/Trash", MailboxRole::Trash),
            ("Work", MailboxRole::Custom),
            ("Work/Projects", MailboxRole::Custom),
        ],
        "[Gmail] itself holds no mail"
    );
    assert_eq!(listed[9].path, ["Work", "Projects"]);
}

#[test]
fn a_person_s_label_by_the_name_of_one_of_gmail_s_own_places_stays_theirs() {
    let server = TestServer::gmail();
    server.add_label("Archive");
    let listed = server.gmail_session().mailboxes().unwrap();
    let archive = listed.iter().find(|mailbox| mailbox.id.as_str() == "Archive").unwrap();
    assert_eq!(archive.role, MailboxRole::Custom, "Gmail archives by taking the Inbox off, not into a folder");
}

#[test]
fn a_server_that_isn_t_gmail_s_is_refused() {
    let server = TestServer::new();
    let refused = server.gmail_session().mailboxes();
    assert!(matches!(refused, Err(ServerError::Refused(why)) if why.contains("isn’t Gmail’s")));
}

#[test]
fn without_all_mail_shown_over_imap_the_account_can_t_be_read() {
    let server = TestServer::gmail();
    server.hide("[Gmail]/All Mail");
    let refused = server.gmail_session().mailboxes();
    assert!(matches!(refused, Err(ServerError::Refused(why)) if why.contains("Show in IMAP")));
}

#[test]
fn the_account_is_read_whole_not_a_mailbox_at_a_time() {
    let server = TestServer::gmail();
    let mut session = server.gmail_session();
    let mailboxes = session.mailboxes().unwrap();
    assert_eq!(session.scopes(&mailboxes), [SyncScope::Account]);
    let inbox = SyncScope::Mailbox(RemoteMailboxId::new("INBOX"));
    assert!(matches!(session.sync(&inbox, &SyncState::default()), Err(ServerError::Refused(_))));
    assert!(matches!(session.older(&inbox, &SyncState::default()), Err(ServerError::Refused(_))));
}

#[test]
fn gmail_files_what_it_sends_itself() {
    let smtp = TestSmtp::new(PASSWORD);
    let mut transport = GmailImapTransport::new(smtp.submission(keeping(Some(PASSWORD))));
    let built = builder::build(&draft_save(None).copy, Purpose::Transmission, draft_save(None).stamp);
    transport.send(&built).unwrap();
    assert_eq!(smtp.taken().len(), 1);
    assert_eq!(transport.file_sent(&built, &RemoteMailboxId::new("[Gmail]/Sent Mail")), Ok(()));
}
