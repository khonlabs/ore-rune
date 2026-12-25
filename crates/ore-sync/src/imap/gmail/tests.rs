use ore_core::{MailboxRole, Receipt, RemoteMailboxId, ServerError, SyncScope, SyncState};
use ore_mime::builder::{self, Purpose};

use super::GmailImapTransport;
use crate::demo::tests::draft_save;
use crate::imap::testing::gmail::{ALL_MAIL, in_all_mail};
use crate::imap::testing::{PASSWORD, TestServer, keeping};
use crate::smtp::testing::TestSmtp;
use crate::{Session, Sought, Transport};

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
fn what_gmail_sent_is_found_in_its_sent_by_the_message_id_it_came_with() {
    let (smtp, server) = (TestSmtp::new(PASSWORD), TestServer::gmail());
    let submission = smtp.submission(keeping(Some(PASSWORD)));
    let mut transport = GmailImapTransport::new(submission, server.dial(keeping(Some(PASSWORD))));
    let built = builder::build(&draft_save().copy, Purpose::Transmission, draft_save().stamp);
    assert_eq!(transport.send(&built), Ok(None));
    assert_eq!(server.connections(), 0, "it isn't looked for unless its answer never comes");

    let sought = Sought {
        message_id: built.message_id.clone(),
        since: draft_save().stamp.date,
        sent: Some(RemoteMailboxId::new("[Gmail]/Sent Mail")),
        goes_in_doubt: false,
    };
    let source = String::from_utf8(built.senders_copy().bytes()).unwrap();
    // In All Mail, but a draft, or one that speaks of it, isn't it.
    server.deliver_labelled(ALL_MAIL, &source, &[], &["\\Draft"]);
    let speaks_of_it = source.replacen("Message-ID: <", "Message-ID: <re-", 1);
    server.deliver_labelled(ALL_MAIL, &speaks_of_it, &[], &["\\Sent"]);
    assert_eq!(transport.find_sent(&sought), Ok(None));

    let renamed = "Message-ID: <CA1@mail.gmail.com>\r\nX-Google-Original-Message-ID: ";
    let uid = server.deliver_labelled(ALL_MAIL, &source.replacen("Message-ID: ", renamed, 1), &[], &["\\Sent"]);
    let went = Receipt { message_id: "CA1@mail.gmail.com".to_owned(), kept_as: Some(in_all_mail(uid)) };
    assert_eq!(transport.find_sent(&sought), Ok(Some(went.clone())));
    let unshown = Sought { sent: None, ..sought };

    // Hidden from IMAP, Sent has it all the same; without All Mail, nothing tells.
    server.hide("[Gmail]/Sent Mail");
    let reaching = || {
        let submission = smtp.submission(keeping(Some(PASSWORD)));
        GmailImapTransport::new(submission, server.dial(keeping(Some(PASSWORD)))).find_sent(&unshown)
    };
    assert_eq!(reaching(), Ok(Some(went)));
    server.hide(ALL_MAIL);
    assert!(matches!(reaching(), Err(ServerError::Refused(why)) if why.contains("Show in IMAP")));
}
