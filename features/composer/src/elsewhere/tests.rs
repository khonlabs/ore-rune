use ore_core::{
    Account, AccountId, Address, Attachments, Category, ChangeSet, Directory, DraftVersion, Flags, Header, Mailbox,
    MailboxId, MailboxRole, MessageId, Provider, RemoteMailboxId, RemoteRef, SyncScope, fixture,
};

use super::*;
use crate::tests::{Host, drafted};
use crate::writing::Writing;
use crate::{Request, following::go_on_anyway, leaving, open, poll};

const OUTLOOK: AccountId = AccountId(9);

/// The draft as Outlook lists it in `version`, saying what a listing says of one: nothing else tells of
/// what was written on in it.
fn lists(host: &mut Host, version: &str) {
    let drafts = RemoteMailboxId::new("drafts");
    let draft = Header {
        reference: RemoteRef::new("d1"),
        mailboxes: vec![drafts.clone()],
        from: Address::email("ploy9@ore.example"),
        to: vec![Address::email("anan@example.com")],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: Vec::new(),
        subject: "Terms".to_owned(),
        preview: "The terms".to_owned(),
        received: fixture::DAY0,
        flags: Flags::DRAFT.union(Flags::SEEN),
        message_id: Some("d1@ore.example".to_owned()),
        original_message_id: None,
        in_reply_to: None,
        references: Vec::new(),
        thread_hint: None,
        size: None,
        list_id: None,
        attachments: Attachments::Unlisted { files: false },
        draft_id: None,
        version: Some(DraftVersion::new(version)),
        revised: false,
        category: Category::default(),
    };
    let listed = ChangeSet { upserts: vec![draft], ..ChangeSet::new(SyncScope::Mailbox(drafts)) };
    host.store.apply_changes(OUTLOOK, listed).unwrap();
}

/// A draft written on the person's phone, taken up here saying "The terms".
fn taken_up() -> (Host, ComposerId, MessageId) {
    let mut host = Host::new();
    let account = Account::new(OUTLOOK, Provider::Microsoft(Directory::Personal), "ploy9@ore.example", "Ploy");
    let drafts = Mailbox::new(MailboxId(90), OUTLOOK, MailboxRole::Drafts, "Drafts");
    let drafts = Mailbox { remote: Some(RemoteMailboxId::new("drafts")), ..drafts };
    host.store.add_account(account, vec![drafts]).unwrap();
    lists(&mut host, "1");
    let draft = in_drafts(&host)[0];
    assert!(open(&mut host, Request::Edit(draft)));
    let id = host.dock.composers()[0].id;
    crate::read(&mut host, id, drafted("The terms"));
    host.reads.clear();
    (host, id, draft)
}

fn in_drafts(host: &Host) -> Vec<MessageId> {
    host.store.messages_in(ore_core::Scope::Mailbox(MailboxId(90))).to_vec()
}

fn writing(host: &Host, id: ComposerId) -> &Writing {
    host.dock.writing(id).unwrap()
}

fn types(host: &mut Host, id: ComposerId, text: &str, now: f64) {
    host.dock.writing_mut(id).unwrap().insert(text, now);
}

fn asks(host: &Host, id: ComposerId) -> bool {
    host.dock.composer(id).unwrap().questions.asked().is_some()
}

#[test]
fn a_draft_written_on_elsewhere_meanwhile_is_never_put_out_of_the_way() {
    let (mut host, id, theirs) = taken_up();
    lists(&mut host, "2");
    assert_eq!(in_drafts(&host), [theirs], "the same message, in another version");
    types(&mut host, id, " we spoke of", 1.0);
    poll(&mut host, 60.0);
    assert_eq!(host.reads, [(id, theirs, Reads::Draft)], "read anew, before anything is kept");
    assert_eq!((host.saves, host.dock.ready(id).is_ok()), (0, false));

    crate::read(&mut host, id, drafted("The terms, and the price"));
    poll(&mut host, 61.0);
    assert!(asks(&host, id), "whether to go on");
    go_on_anyway(&mut host, id);
    let ours = writing(&host, id).filed.unwrap();
    assert_ne!(ours, theirs);
    let kept = in_drafts(&host);
    assert!(kept.contains(&ours) && kept.contains(&theirs), "both are in Drafts");
    assert_eq!(host.store.draft(theirs), None, "theirs as it was written");
    // Its own, it opens by itself: the composer is no longer the other's.
    assert!(open(&mut host, Request::Edit(theirs)));
    assert_eq!(host.dock.composers().len(), 2);
}

#[test]
fn a_draft_its_server_alone_touched_goes_on_unasked() {
    let (mut host, id, draft) = taken_up();
    lists(&mut host, "2");
    types(&mut host, id, " we spoke of", 1.0);
    poll(&mut host, 60.0);
    crate::read(&mut host, id, drafted("The terms"));
    assert_eq!((host.saves, writing(&host, id).filed), (1, Some(draft)), "kept at once, in its place");
    poll(&mut host, 61.0);
    assert!(!asks(&host, id));
    assert_eq!(in_drafts(&host), [draft]);
}

#[test]
fn a_draft_left_alone_here_shows_what_was_written_of_it_elsewhere() {
    let (mut host, id, draft) = taken_up();
    lists(&mut host, "2");
    poll(&mut host, 1.0);
    // Written on again as it was read: that is read in turn.
    lists(&mut host, "3");
    crate::read(&mut host, id, drafted("The terms, and"));
    assert_eq!((host.reads.len(), writing(&host, id).draft.text.as_str()), (2, "The terms"));
    crate::read(&mut host, id, drafted("The terms, and the price"));
    poll(&mut host, 2.0);
    assert_eq!(writing(&host, id).edit(Field::Body).text, "The terms, and the price");
    assert!(!asks(&host, id) && host.saves == 0, "as if opened now");

    types(&mut host, id, "!", 3.0);
    poll(&mut host, 60.0);
    assert_eq!((host.saves, in_drafts(&host)), (1, vec![draft]), "whose place it takes");
}

#[test]
fn a_composer_closed_before_another_version_is_read_keeps_what_was_written_in_both() {
    for heard in [true, false] {
        let (mut host, id, theirs) = taken_up();
        types(&mut host, id, " we spoke of", 1.0);
        lists(&mut host, "2");
        if heard {
            poll(&mut host, 1.1);
        }
        leaving::close(&mut host, id);
        assert!(host.dock.is_empty());
        assert_eq!((in_drafts(&host).len(), host.store.draft(theirs)), (2, None));
    }
}

#[test]
fn another_version_that_cant_be_read_is_asked_about() {
    let (mut host, id, theirs) = taken_up();
    lists(&mut host, "2");
    poll(&mut host, 1.0);
    crate::read(&mut host, id, Original::default());
    poll(&mut host, 2.0);
    assert!(asks(&host, id));
    leaving::let_go(&mut host, id);
    assert_eq!((in_drafts(&host), host.store.draft(theirs)), (vec![theirs], None));
}
