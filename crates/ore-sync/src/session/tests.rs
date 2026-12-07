use ore_core::{MailboxRole, RemoteMailbox, RemoteMailboxId, SyncScope};

use super::mailbox_scopes;

#[test]
fn mailboxes_are_read_inbox_first_and_copies_of_the_rest_never() {
    let mailbox = |name: &str, role| RemoteMailbox::new(RemoteMailboxId::new(name), role, name);
    let listed = [
        mailbox("Trash", MailboxRole::Trash),
        mailbox("Receipts", MailboxRole::Custom),
        mailbox("Junk", MailboxRole::Junk),
        mailbox("All Mail", MailboxRole::AllMail),
        mailbox("Flagged", MailboxRole::Flagged),
        mailbox("Drafts", MailboxRole::Drafts),
        mailbox("INBOX", MailboxRole::Inbox),
        mailbox("Archive", MailboxRole::Archive),
        mailbox("Sent", MailboxRole::Sent),
        mailbox("Notes", MailboxRole::Custom),
    ];
    let order: Vec<_> = mailbox_scopes(&listed)
        .into_iter()
        .map(|scope| match scope {
            SyncScope::Mailbox(id) => id.as_str().to_owned(),
            SyncScope::Account => "account".to_owned(),
        })
        .collect();
    assert_eq!(order, ["INBOX", "Sent", "Drafts", "Archive", "Receipts", "Notes", "Junk", "Trash"]);
}
