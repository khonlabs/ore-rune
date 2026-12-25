use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::*;
use crate::fixture::DAY0;
use crate::search::BodyTexts;
use crate::{Action, Address, Body, Category, Flags, MailIntent, Organization, Provider, SearchQuery, ServerHits};

const FOLDERS: AccountId = AccountId(1);
const INBOX: MailboxId = MailboxId(1);
const ARCHIVE: MailboxId = MailboxId(2);
const JUNK: MailboxId = MailboxId(3);
const TRASH: MailboxId = MailboxId(4);
const SENT: MailboxId = MailboxId(5);
const PROJECTS: MailboxId = MailboxId(6);

const LABELS: AccountId = AccountId(2);
const L_INBOX: MailboxId = MailboxId(11);
const L_ALL: MailboxId = MailboxId(12);
const L_SPAM: MailboxId = MailboxId(13);
const L_TRASH: MailboxId = MailboxId(14);
const L_SENT: MailboxId = MailboxId(15);
const L_STARRED: MailboxId = MailboxId(16);
const DESIGN: MailboxId = MailboxId(17);
const TRAVEL: MailboxId = MailboxId(18);

fn store() -> MailStore {
    let mut store = MailStore::new();
    let folders = Account::new(FOLDERS, Provider::Imap(crate::fixture::servers()), "me@home.example", "Me");
    let mailbox = |id, account, role, name| Mailbox::new(id, account, role, name);
    store
        .add_account(
            folders,
            vec![
                mailbox(TRASH, FOLDERS, MailboxRole::Trash, "Trash"),
                mailbox(INBOX, FOLDERS, MailboxRole::Inbox, "INBOX"),
                mailbox(ARCHIVE, FOLDERS, MailboxRole::Archive, "Archive"),
                mailbox(JUNK, FOLDERS, MailboxRole::Junk, "Junk"),
                mailbox(SENT, FOLDERS, MailboxRole::Sent, "Sent"),
                mailbox(PROJECTS, FOLDERS, MailboxRole::Custom, "Projects"),
            ],
        )
        .unwrap();
    let labels = Account::new(LABELS, Provider::Gmail, "me@work.example", "Me").with_organization(Organization::Labels);
    store
        .add_account(
            labels,
            vec![
                mailbox(L_INBOX, LABELS, MailboxRole::Inbox, "INBOX"),
                mailbox(L_ALL, LABELS, MailboxRole::AllMail, "All Mail"),
                mailbox(L_SPAM, LABELS, MailboxRole::Junk, "Spam"),
                mailbox(L_TRASH, LABELS, MailboxRole::Trash, "Trash"),
                mailbox(L_SENT, LABELS, MailboxRole::Sent, "Sent"),
                mailbox(L_STARRED, LABELS, MailboxRole::Flagged, "Starred"),
                mailbox(DESIGN, LABELS, MailboxRole::Custom, "Design"),
                mailbox(TRAVEL, LABELS, MailboxRole::Custom, "Travel"),
            ],
        )
        .unwrap();
    store
}

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_796_428_800 + seconds).unwrap()
}

fn new(account: AccountId, mailboxes: &[MailboxId], seconds: i64) -> NewMessage {
    NewMessage {
        account,
        mailboxes: mailboxes.to_vec(),
        from: Address::new("Ploy", "ploy@example.com").into(),
        subject: format!("Message at {seconds}"),
        received: at(seconds),
        ..NewMessage::default()
    }
}

fn add(store: &mut MailStore, account: AccountId, mailboxes: &[MailboxId], seconds: i64) -> MessageId {
    store.ingest(new(account, mailboxes, seconds)).unwrap()
}

fn shown(store: &MailStore, scope: Scope) -> Vec<MessageId> {
    store.messages_in(scope)
}

fn mailbox(id: MailboxId) -> Scope {
    Scope::Mailbox(id)
}

fn apply(store: &mut MailStore, action: Action, messages: &[MessageId]) -> Undo {
    store.apply(&MailIntent::new(action, messages.iter().copied()), DAY0).unwrap()
}

// Accounts and mailboxes.

#[test]
fn mailboxes_keep_sidebar_order() {
    let store = store();
    let order: Vec<MailboxId> = store.mailboxes_of(FOLDERS).map(|m| m.id).collect();
    assert_eq!(order, [INBOX, SENT, ARCHIVE, JUNK, TRASH, PROJECTS]);
    assert_eq!(store.mailbox_with_role(LABELS, MailboxRole::Junk).map(|m| m.id), Some(L_SPAM));
    assert!(store.mailbox_with_role(LABELS, MailboxRole::Archive).is_none());
}

#[test]
fn adding_an_account_twice_or_with_foreign_mailboxes_fails() {
    let mut store = store();
    let revision = store.revision();
    let again = Account::new(FOLDERS, Provider::Imap(crate::fixture::servers()), "x@example.com", "X");
    assert_eq!(store.add_account(again, Vec::new()), Err(StoreError::DuplicateAccount(FOLDERS)));
    let other = Account::new(AccountId(3), Provider::Imap(crate::fixture::servers()), "y@example.com", "Y");
    let foreign = vec![Mailbox::new(MailboxId(30), FOLDERS, MailboxRole::Inbox, "INBOX")];
    assert_eq!(store.add_account(other.clone(), foreign), Err(StoreError::UnknownAccount(FOLDERS)));
    let taken = vec![Mailbox::new(INBOX, other.id, MailboxRole::Inbox, "INBOX")];
    assert_eq!(store.add_account(other, taken), Err(StoreError::DuplicateMailbox(INBOX)));
    assert_eq!(store.revision(), revision);
    assert_eq!(store.accounts().len(), 2);
}

#[test]
fn mail_thrown_away_lies_in_trash_or_junk_trash_first() {
    let mut store = store();
    let kept = add(&mut store, FOLDERS, &[INBOX], 1);
    let junk = add(&mut store, FOLDERS, &[JUNK], 2);
    let trash = add(&mut store, FOLDERS, &[TRASH], 3);
    let both = add(&mut store, LABELS, &[L_SPAM, L_TRASH, DESIGN], 4);
    let discarded = |id| store.discarded(store.message(id).unwrap());
    assert_eq!(discarded(kept), None);
    assert_eq!(discarded(junk), Some(Discarded::Junk));
    assert_eq!(discarded(trash), Some(Discarded::Trash));
    assert_eq!(discarded(both), Some(Discarded::Trash));
    // In Junk counts wherever else it is: spam in Trash too still tells a spammer it was read.
    let is_junk = |id| store.is_junk(store.message(id).unwrap());
    assert!(!is_junk(kept) && !is_junk(trash));
    assert!(is_junk(junk) && is_junk(both));
}

#[test]
fn mail_moves_to_its_own_accounts_mailboxes_it_isnt_in() {
    let mut store = store();
    let filed = add(&mut store, FOLDERS, &[INBOX], 1);
    let labelled = add(&mut store, LABELS, &[L_INBOX, DESIGN], 2);
    let targets = |ids: &[MessageId]| -> Vec<MailboxId> {
        let messages: Vec<&Message> = ids.iter().map(|id| store.message(*id).unwrap()).collect();
        store.move_targets(&messages, std::slice::from_ref(&messages), DAY0).into_iter().map(|m| m.id).collect()
    };
    assert_eq!(targets(&[filed]), [ARCHIVE, JUNK, TRASH, PROJECTS], "in sidebar order");
    // Nothing is moved into All Mail or Starred, which follow from the rest, nor into Sent.
    assert_eq!(targets(&[labelled]), [L_SPAM, L_TRASH, TRAVEL]);
    assert!(targets(&[filed, labelled]).is_empty(), "each account moves mail among its own mailboxes");
    assert!(targets(&[]).is_empty());
}

#[test]
fn several_messages_move_anywhere_not_every_one_of_them_is() {
    let mut store = store();
    let inbox = add(&mut store, FOLDERS, &[INBOX], 1);
    let archived = add(&mut store, FOLDERS, &[ARCHIVE], 2);
    let messages = [store.message(inbox).unwrap(), store.message(archived).unwrap()];
    let rows = messages.map(|message| vec![message]);
    let targets: Vec<MailboxId> = store.move_targets(&messages, &rows, DAY0).into_iter().map(|m| m.id).collect();
    assert_eq!(targets, [INBOX, ARCHIVE, JUNK, TRASH, PROJECTS], "each has somewhere to go in both");
}

// Ingesting and listing.

#[test]
fn mailboxes_list_their_messages_newest_first() {
    let mut store = store();
    let a = add(&mut store, FOLDERS, &[INBOX], 100);
    let b = add(&mut store, FOLDERS, &[INBOX], 300);
    let c = add(&mut store, FOLDERS, &[INBOX], 200);
    // Equal times put the later arrival first, whatever order they come in.
    let d = add(&mut store, FOLDERS, &[INBOX], 200);
    assert_eq!(shown(&store, mailbox(INBOX)), [b, d, c, a]);
    assert_eq!(store.unread_count(mailbox(INBOX)), 4);
    assert!(shown(&store, mailbox(MailboxId(99))).is_empty());
}

#[test]
fn ingesting_rejects_what_the_account_cannot_hold() {
    let mut store = store();
    let revision = store.revision();
    let cases = [
        (new(AccountId(9), &[INBOX], 0), StoreError::UnknownAccount(AccountId(9))),
        (new(FOLDERS, &[MailboxId(99)], 0), StoreError::UnknownMailbox(MailboxId(99))),
        (new(FOLDERS, &[L_INBOX], 0), StoreError::UnknownMailbox(L_INBOX)),
        (new(LABELS, &[L_INBOX, L_STARRED], 0), StoreError::Derived(L_STARRED)),
    ];
    for (message, error) in cases {
        assert_eq!(store.ingest(message), Err(error));
    }
    assert_eq!(store.revision(), revision);
}

#[test]
fn unified_scopes_merge_every_account() {
    let mut store = store();
    let a = add(&mut store, FOLDERS, &[INBOX], 100);
    let b = add(&mut store, LABELS, &[L_INBOX, DESIGN], 300);
    let c = add(&mut store, FOLDERS, &[INBOX], 200);
    let sent = add(&mut store, LABELS, &[L_SENT], 50);
    store.apply(&MailIntent::one(Action::MarkRead(true), c), DAY0).unwrap();
    assert_eq!(shown(&store, Scope::AllInboxes), [b, c, a]);
    assert_eq!(store.unread_count(Scope::AllInboxes), 2);
    assert_eq!(shown(&store, Scope::AllSent), [sent]);
    assert_eq!(shown(&store, Scope::AllMail), [b, c, a, sent]);
}

#[test]
fn derived_mailboxes_follow_from_the_rest() {
    let mut store = store();
    let labelled = add(&mut store, LABELS, &[DESIGN], 300);
    let inbox = add(&mut store, LABELS, &[L_INBOX], 200);
    let spam = add(&mut store, LABELS, &[L_SPAM], 100);
    let elsewhere = add(&mut store, FOLDERS, &[INBOX], 400);
    assert_eq!(shown(&store, mailbox(L_ALL)), [labelled, inbox]);
    apply(&mut store, Action::Flag(true), &[inbox, spam, elsewhere]);
    assert_eq!(shown(&store, mailbox(L_STARRED)), [inbox]);
    assert_eq!(store.unread_count(mailbox(L_STARRED)), 1);
    // Flagged spans accounts, and leaves out what was thrown away.
    assert_eq!(shown(&store, Scope::Flagged), [elsewhere, inbox]);
}

#[test]
fn what_a_scope_counts_is_what_it_lists() {
    let mut store = crate::fixture::demo();
    let some = shown(&store, Scope::AllInboxes)[..2].to_vec();
    apply(&mut store, Action::Snooze { until: DAY0 }, &some);
    let mailboxes = store.mailboxes().iter().map(|mailbox| Scope::Mailbox(mailbox.id));
    let unified = [Scope::AllInboxes, Scope::Flagged, Scope::AllSent, Scope::AllMail, Scope::Snoozed];
    for scope in mailboxes.chain(unified) {
        let listed = shown(&store, scope);
        assert_eq!(store.count(scope), listed.len(), "{scope:?}");
        for message in store.messages.values() {
            assert_eq!(store.is_listed(scope, message), listed.contains(&message.id), "{scope:?}");
        }
        let unread: Vec<&Message> =
            listed.iter().filter_map(|id| store.message(*id)).filter(|message| !message.is_read()).collect();
        assert_eq!(store.unread_count(scope), unread.len(), "{scope:?}");
        let conversations: BTreeSet<ThreadId> = unread.iter().map(|message| message.thread).collect();
        assert_eq!(store.unread_conversations(scope), conversations.len(), "{scope:?}");
    }
}

#[test]
fn a_listing_holds_while_mail_is_only_marked_and_not_once_it_is_filed_or_joined() {
    let mut store = store();
    let [read, other] = [10, 20].map(|seconds| add(&mut store, LABELS, &[L_INBOX], seconds));
    let mut before = (0, 0);
    let mut moved = |store: &MailStore| {
        let after = (store.listing_revision(Scope::AllInboxes), store.listing_revision(Scope::Flagged));
        let moved = (after.0 != before.0, after.1 != before.1);
        before = after;
        moved
    };
    assert_eq!(moved(&store), (true, true), "mail came");
    let revision = store.revision();
    apply(&mut store, Action::MarkRead(true), &[read]);
    apply(&mut store, Action::Flag(true), &[read]);
    assert!(store.revision() > revision);
    assert_eq!(moved(&store), (false, true), "Flagged lists what is flagged, so a mark may change it");
    let starred = store.listing_revision(mailbox(L_STARRED));
    apply(&mut store, Action::Flag(false), &[read]);
    assert_ne!(store.listing_revision(mailbox(L_STARRED)), starred);

    for action in [
        Action::Labels { add: vec![DESIGN], remove: vec![] },
        Action::Sort(Category::Social),
        Action::Snooze { until: DAY0 },
        Action::Trash,
    ] {
        moved(&store);
        apply(&mut store, action.clone(), &[other]);
        assert!(moved(&store).0, "{action:?}");
    }
    let answer = NewMessage { message_id: Some("1".into()), subject: "Plan".into(), ..new(LABELS, &[L_INBOX], 30) };
    store.ingest(answer.clone()).unwrap();
    moved(&store);
    let joins = NewMessage { message_id: Some("2".into()), in_reply_to: Some("1".into()), received: at(40), ..answer };
    store.ingest(joins).unwrap();
    assert!(moved(&store).0, "a conversation has more of it");
}

// Intents on folders.

#[test]
fn folders_move_a_message_from_one_to_another() {
    let mut store = store();
    let m = add(&mut store, FOLDERS, &[INBOX], 100);
    apply(&mut store, Action::Archive, &[m]);
    assert_eq!(*store.message(m).unwrap().mailboxes, [ARCHIVE]);
    assert!(shown(&store, mailbox(INBOX)).is_empty());
    assert_eq!(store.unread_count(mailbox(INBOX)), 0);
    assert_eq!(store.unread_count(mailbox(ARCHIVE)), 1);

    apply(&mut store, Action::Trash, &[m]);
    assert_eq!(*store.message(m).unwrap().mailboxes, [TRASH]);
    assert!(shown(&store, Scope::AllMail).is_empty());

    apply(&mut store, Action::MoveToInbox, &[m]);
    assert_eq!(shown(&store, mailbox(INBOX)), [m]);

    apply(&mut store, Action::Move { to: PROJECTS, from: Some(INBOX) }, &[m]);
    assert_eq!(*store.message(m).unwrap().mailboxes, [PROJECTS]);

    apply(&mut store, Action::MarkJunk, &[m]);
    assert_eq!(*store.message(m).unwrap().mailboxes, [JUNK]);
}

#[test]
fn folders_have_no_labels() {
    let mut store = store();
    let m = add(&mut store, FOLDERS, &[INBOX], 100);
    let labels = Action::Labels { add: vec![PROJECTS], remove: Vec::new() };
    assert_eq!(store.apply(&MailIntent::one(labels, m), DAY0), Err(StoreError::NoLabels(FOLDERS)));
}

// Intents on labels.

#[test]
fn archiving_takes_the_inbox_label_off() {
    let mut store = store();
    let m = add(&mut store, LABELS, &[L_INBOX, DESIGN], 100);
    apply(&mut store, Action::Archive, &[m]);
    assert_eq!(*store.message(m).unwrap().mailboxes, [DESIGN]);
    assert_eq!(shown(&store, mailbox(DESIGN)), [m]);
    assert_eq!(shown(&store, mailbox(L_ALL)), [m]);
    assert!(shown(&store, mailbox(L_INBOX)).is_empty());
}

#[test]
fn trash_and_spam_keep_labels_but_show_only_there() {
    let mut store = store();
    let m = add(&mut store, LABELS, &[L_INBOX, DESIGN], 100);
    apply(&mut store, Action::Trash, &[m]);
    assert_eq!(*store.message(m).unwrap().mailboxes, [L_TRASH, DESIGN]);
    assert_eq!(shown(&store, mailbox(L_TRASH)), [m]);
    assert!(shown(&store, mailbox(DESIGN)).is_empty());
    assert!(shown(&store, mailbox(L_ALL)).is_empty());
    assert_eq!(store.unread_count(mailbox(DESIGN)), 0);

    apply(&mut store, Action::MarkJunk, &[m]);
    assert_eq!(*store.message(m).unwrap().mailboxes, [L_SPAM, DESIGN]);

    apply(&mut store, Action::MoveToInbox, &[m]);
    assert_eq!(*store.message(m).unwrap().mailboxes, [L_INBOX, DESIGN]);
    assert_eq!(shown(&store, mailbox(DESIGN)), [m]);
}

#[test]
fn moving_a_labelled_message_relabels_it() {
    let mut store = store();
    let m = add(&mut store, LABELS, &[L_INBOX, DESIGN], 100);
    apply(&mut store, Action::Move { to: TRAVEL, from: Some(DESIGN) }, &[m]);
    assert_eq!(*store.message(m).unwrap().mailboxes, [TRAVEL]);

    apply(&mut store, Action::Labels { add: vec![DESIGN, L_INBOX], remove: vec![TRAVEL] }, &[m]);
    assert_eq!(*store.message(m).unwrap().mailboxes, [L_INBOX, DESIGN]);
}

#[test]
fn nothing_is_filed_where_it_cannot_be() {
    let mut store = store();
    let m = add(&mut store, LABELS, &[L_INBOX], 100);
    let cases = [
        (Action::Move { to: L_STARRED, from: None }, StoreError::Derived(L_STARRED)),
        (
            Action::Move { to: L_SENT, from: None },
            StoreError::NotMovedInto { mailbox: L_SENT, role: MailboxRole::Sent },
        ),
        (
            Action::Move { to: L_SPAM, from: None },
            StoreError::NotMovedInto { mailbox: L_SPAM, role: MailboxRole::Junk },
        ),
        (Action::Move { to: INBOX, from: None }, StoreError::OtherAccount { mailbox: INBOX, message: m }),
        (Action::Move { to: MailboxId(99), from: None }, StoreError::UnknownMailbox(MailboxId(99))),
        (Action::Labels { add: vec![L_ALL], remove: Vec::new() }, StoreError::Derived(L_ALL)),
    ];
    let revision = store.revision();
    for (action, error) in cases {
        assert_eq!(store.apply(&MailIntent::one(action, m), DAY0), Err(error));
    }
    assert_eq!(store.revision(), revision);
    assert_eq!(*store.message(m).unwrap().mailboxes, [L_INBOX]);
}

#[test]
fn a_batch_that_fails_for_one_message_changes_none() {
    let mut store = store();
    let m = add(&mut store, FOLDERS, &[INBOX], 100);
    let revision = store.revision();
    let intent = MailIntent::new(Action::Archive, [m, MessageId(99)]);
    assert_eq!(store.apply(&intent, DAY0), Err(StoreError::UnknownMessage(MessageId(99))));
    assert_eq!(store.revision(), revision);
    assert_eq!(*store.message(m).unwrap().mailboxes, [INBOX]);
}

#[test]
fn an_account_without_the_mailbox_asked_for_refuses() {
    let mut store = store();
    let bare = AccountId(3);
    let inbox = MailboxId(31);
    let account = Account::new(bare, Provider::Imap(crate::fixture::servers()), "bare@example.com", "Bare");
    store.add_account(account, vec![Mailbox::new(inbox, bare, MailboxRole::Inbox, "INBOX")]).unwrap();
    let m = add(&mut store, bare, &[inbox], 100);
    for (action, role) in [
        (Action::Archive, MailboxRole::Archive),
        (Action::Trash, MailboxRole::Trash),
        (Action::MarkJunk, MailboxRole::Junk),
    ] {
        assert_eq!(
            store.apply(&MailIntent::one(action, m), DAY0),
            Err(StoreError::NoMailboxWithRole { account: bare, role })
        );
    }
}

// Undo.

#[test]
fn asking_for_what_is_already_true_changes_nothing() {
    let mut store = store();
    let m = add(&mut store, FOLDERS, &[ARCHIVE], 100);
    let revision = store.revision();
    assert!(apply(&mut store, Action::Archive, &[m]).is_empty());
    assert!(apply(&mut store, Action::MarkRead(false), &[m]).is_empty());
    assert_eq!(store.revision(), revision);
}

#[test]
fn undo_takes_back_only_its_own_change() {
    let mut store = store();
    let m = add(&mut store, FOLDERS, &[INBOX], 100);
    let archived = apply(&mut store, Action::Archive, &[m]);
    assert_eq!(archived.messages().collect::<Vec<_>>(), [m]);
    apply(&mut store, Action::Flag(true), &[m]);
    store.undo(&archived, DAY0);
    let message = store.message(m).unwrap();
    assert_eq!(*message.mailboxes, [INBOX]);
    assert!(message.is_flagged(), "a flag set since survives");

    let read = apply(&mut store, Action::MarkRead(true), &[m]);
    apply(&mut store, Action::Flag(false), &[m]);
    store.undo(&read, DAY0);
    assert_eq!(store.message(m).unwrap().flags, Flags::empty());
}

#[test]
fn undo_leaves_a_message_moved_again_where_it_is() {
    let mut store = store();
    let m = add(&mut store, FOLDERS, &[INBOX], 100);
    let archived = apply(&mut store, Action::Archive, &[m]);
    apply(&mut store, Action::Move { to: PROJECTS, from: None }, &[m]);
    store.undo(&archived, DAY0);
    assert_eq!(*store.message(m).unwrap().mailboxes, [PROJECTS]);
}

#[test]
fn undo_puts_labels_back_whatever_other_label_changed_since() {
    let mut store = store();
    let m = add(&mut store, LABELS, &[L_INBOX, DESIGN], 100);
    let snoozed = apply(&mut store, Action::Snooze { until: at(9_000) }, &[m]);
    apply(&mut store, Action::Labels { add: vec![TRAVEL], remove: vec![DESIGN] }, &[m]);
    store.undo(&snoozed, DAY0);
    assert_eq!(*store.message(m).unwrap().mailboxes, [L_INBOX, TRAVEL], "back in the Inbox, as it is labelled now");
    assert_eq!(store.snoozed_until(m), None);
}

#[test]
fn undo_leaves_labelled_mail_thrown_away_since_in_trash() {
    let mut store = store();
    let m = add(&mut store, LABELS, &[L_INBOX, DESIGN], 100);
    let archived = apply(&mut store, Action::Archive, &[m]);
    apply(&mut store, Action::Trash, &[m]);
    let thrown = store.message(m).unwrap().mailboxes.clone();
    store.undo(&archived, DAY0);
    assert_eq!(store.message(m).unwrap().mailboxes, thrown);
}

/// The snooze is part of where the message was put: it ends only when that is taken back.
#[test]
fn undo_of_a_snooze_keeps_it_where_the_message_isnt_put_back() {
    let mut store = store();
    let m = add(&mut store, FOLDERS, &[INBOX], 100);
    let snoozed = apply(&mut store, Action::Snooze { until: at(9_000) }, &[m]);
    // Moved from elsewhere, as its server tells.
    store.change(m, |message| message.mailboxes = [PROJECTS].into());
    store.undo(&snoozed, DAY0);
    assert_eq!(*store.message(m).unwrap().mailboxes, [PROJECTS]);
    assert_eq!(store.snoozed_until(m), Some(at(9_000)));
}

#[test]
fn undo_of_a_batch_restores_each_message() {
    let mut store = store();
    let a = add(&mut store, FOLDERS, &[INBOX], 100);
    let b = add(&mut store, LABELS, &[L_INBOX, DESIGN], 200);
    let trashed = apply(&mut store, Action::Trash, &[a, b]);
    assert_eq!(store.unread_count(Scope::AllInboxes), 0);
    store.undo(&trashed, DAY0);
    assert_eq!(shown(&store, Scope::AllInboxes), [b, a]);
    assert_eq!(store.unread_count(Scope::AllInboxes), 2);
    assert_eq!(shown(&store, mailbox(DESIGN)), [b]);
}

#[test]
fn deleting_forever_forgets_the_message() {
    let mut store = store();
    let m = add(&mut store, FOLDERS, &[TRASH], 100);
    store.set_body(m, Body::text("bye")).unwrap();
    assert!(apply(&mut store, Action::DeleteForever, &[m]).is_empty());
    assert!(store.message(m).is_none());
    assert!(shown(&store, mailbox(TRASH)).is_empty());
    let changes = store.take_changes();
    assert_eq!(changes.removed().collect::<Vec<_>>(), [m]);
    assert_eq!(changes.bodies().count(), 0, "its body goes with it");
    assert_eq!(store.set_body(m, Body::default()), Err(StoreError::UnknownMessage(m)));
}

/// The person is asked first, and mail goes on moving meanwhile: here, or by its server's word.
#[test]
fn only_what_still_lies_in_trash_or_junk_is_deleted_forever() {
    let mut store = store();
    let [trashed, junk, put_back, kept, gone] =
        [(TRASH, 1), (JUNK, 2), (TRASH, 3), (INBOX, 4), (TRASH, 5)].map(|(m, at)| add(&mut store, FOLDERS, &[m], at));
    let asked = MailIntent::new(Action::DeleteForever, [gone, trashed, junk, put_back, kept]);
    apply(&mut store, Action::MoveToInbox, &[put_back]);
    apply(&mut store, Action::DeleteForever, &[gone]);
    store.apply(&asked, DAY0).unwrap();
    let left = [trashed, junk, put_back, kept].map(|id| store.message(id).is_some());
    assert_eq!(left, [false, false, true, true]);
}

#[test]
fn the_id_of_a_message_gone_for_good_is_never_given_again() {
    let mut store = store();
    let kept = add(&mut store, FOLDERS, &[INBOX], 100);
    let gone = add(&mut store, FOLDERS, &[TRASH], 200);
    let mut changes = store.take_changes();
    apply(&mut store, Action::DeleteForever, &[gone]);
    changes.merge(store.take_changes());
    assert_eq!(changes.last_message(), Some(gone));

    let mut restored = open_from(saved(&changes)).unwrap();
    let next = add(&mut restored, FOLDERS, &[INBOX], 300);
    assert!(next > gone && gone > kept, "{next:?} after {gone:?}");
}

// Conversations.

fn reply(
    account: AccountId,
    mailboxes: &[MailboxId],
    seconds: i64,
    subject: &str,
    id: &str,
    parent: &str,
) -> NewMessage {
    NewMessage {
        subject: subject.to_owned(),
        message_id: Some(id.into()),
        in_reply_to: (!parent.is_empty()).then(|| parent.into()),
        references: if parent.is_empty() { [].into() } else { [parent.into()].into() },
        ..new(account, mailboxes, seconds)
    }
}

#[test]
fn replies_join_the_conversation_they_answer() {
    let mut store = store();
    let first = store.ingest(reply(FOLDERS, &[INBOX], 100, "Budget", "<1@x>", "")).unwrap();
    let second = store.ingest(reply(FOLDERS, &[SENT], 200, "Re: Budget", "<2@x>", "<1@X>")).unwrap();
    let third =
        store.ingest(reply(FOLDERS, &[INBOX], 300, "RE[2]: [team] Budget - revised", "<3@x>", "<2@x>")).unwrap();
    assert_eq!(store.conversation(third), [first, second, third]);
    assert_eq!(store.message(first).unwrap().message_id.as_deref(), Some("1@x"));
}

#[test]
fn ids_alone_never_join_conversations_about_something_else() {
    let mut store = store();
    let first = store.ingest(reply(FOLDERS, &[INBOX], 100, "Budget", "<1@x>", "")).unwrap();
    let other = store.ingest(reply(FOLDERS, &[INBOX], 200, "Lunch?", "<2@x>", "<1@x>")).unwrap();
    assert_eq!(store.conversation(other), [other]);
    // Nor across accounts.
    let elsewhere = store.ingest(reply(LABELS, &[L_INBOX], 300, "Re: Budget", "<3@x>", "<1@x>")).unwrap();
    assert_eq!(store.conversation(first), [first]);
    assert_eq!(store.conversation(elsewhere), [elsewhere]);
}

#[test]
fn the_providers_conversation_id_wins() {
    let mut store = store();
    let hinted = |seconds, subject: &str, id: &str, hint: &str| NewMessage {
        thread_hint: Some(hint.into()),
        size: None,
        ..reply(LABELS, &[L_INBOX], seconds, subject, id, "")
    };
    let a = store.ingest(hinted(100, "Plans", "<a@x>", "t1")).unwrap();
    let b = store.ingest(hinted(200, "Something else entirely", "<b@x>", "t1")).unwrap();
    let c = store.ingest(hinted(300, "Plans", "<c@x>", "t2")).unwrap();
    assert_eq!(store.conversation(a), [a, b]);
    assert_eq!(store.conversation(c), [c]);
}

/// Two conversations about "Plans" that Gmail keeps apart, as it does once one is long: "<a@x>" in
/// the older, "<b@x>" and "<c@x>" in the newer, which names the older's message too.
fn split_by_the_provider(store: &mut MailStore) -> [MessageId; 3] {
    let mut hinted = |seconds, id: &str, parent: &str, hint: &str| {
        let message = reply(LABELS, &[L_INBOX], seconds, "Plans", id, parent);
        store.ingest(NewMessage { thread_hint: Some(hint.into()), ..message }).unwrap()
    };
    [hinted(100, "<a@x>", "", "t1"), hinted(200, "<b@x>", "<a@x>", "t2"), hinted(300, "<c@x>", "<b@x>", "t2")]
}

#[test]
fn an_answer_joins_the_conversation_it_answers_and_no_other_the_provider_keeps_apart() {
    let mut store = store();
    let [a, b, c] = split_by_the_provider(&mut store);
    let ancestors = |ids: &[&str]| ids.iter().map(|id| Arc::from(*id)).collect::<Arc<[Arc<str>]>>();

    // Written here, it has no conversation id of the provider's yet.
    let answer = NewMessage {
        references: ancestors(&["<a@x>", "<b@x>", "<c@x>"]),
        ..reply(LABELS, &[L_INBOX], 400, "Re: Plans", "<d@x>", "<c@x>")
    };
    let answer = store.ingest(answer).unwrap();
    assert_eq!(store.conversation(a), [a]);
    assert_eq!(store.conversation(c), [b, c, answer]);

    // Its parent isn't here, so the nearest of its ancestors that is decides.
    let orphan = NewMessage {
        references: ancestors(&["<a@x>", "<b@x>", "<gone@x>"]),
        ..reply(LABELS, &[L_INBOX], 500, "Re: Plans", "<e@x>", "<gone@x>")
    };
    let orphan = store.ingest(orphan).unwrap();
    assert_eq!(store.conversation(a), [a]);
    assert_eq!(store.conversation(orphan), [b, c, answer, orphan]);
}

#[test]
fn junk_cannot_slip_into_a_conversation_by_its_references() {
    let mut store = store();
    let real = store.ingest(reply(FOLDERS, &[INBOX], 100, "Invoice", "<1@x>", "")).unwrap();
    let forged = store.ingest(reply(FOLDERS, &[JUNK], 200, "Re: Invoice", "<2@x>", "<1@x>")).unwrap();
    assert_eq!(store.conversation(real), [real]);
    assert_eq!(store.conversation(forged), [forged]);
}

#[test]
fn a_reply_that_arrives_first_waits_for_its_parent() {
    let mut store = store();
    let child = store.ingest(reply(FOLDERS, &[INBOX], 200, "Re: Plan", "<2@x>", "<1@x>")).unwrap();
    let other_half = store.ingest(reply(FOLDERS, &[INBOX], 300, "Re: Plan", "<3@x>", "<0@x>")).unwrap();
    let parent =
        NewMessage { references: ["<0@x>".into()].into(), ..reply(FOLDERS, &[INBOX], 100, "Plan", "<1@x>", "<0@x>") };
    let parent = store.ingest(parent).unwrap();
    assert_eq!(store.conversation(child), [parent, child, other_half]);
    let thread = store.message(child).unwrap().thread;
    assert!([parent, other_half].iter().all(|m| store.message(*m).unwrap().thread == thread));
}

#[test]
fn a_conversation_leaves_out_what_was_thrown_away() {
    let mut store = store();
    let first = store.ingest(reply(FOLDERS, &[INBOX], 100, "Budget", "<1@x>", "")).unwrap();
    let second = store.ingest(reply(FOLDERS, &[INBOX], 200, "Re: Budget", "<2@x>", "<1@x>")).unwrap();
    apply(&mut store, Action::Trash, &[first]);
    assert_eq!(store.conversation(second), [second]);
    // Opened from Trash, the message itself still shows.
    assert_eq!(store.conversation(first), [first, second]);
    apply(&mut store, Action::DeleteForever, &[first]);
    assert_eq!(store.thread_members(store.message(second).unwrap().thread), [second]);
}

/// A conversation thrown away is read as its row in Trash shows it, whole.
#[test]
fn a_conversation_opened_in_trash_shows_all_of_it_that_lies_there() {
    let mut store = store();
    let first = store.ingest(reply(FOLDERS, &[INBOX], 100, "Budget", "<1@x>", "")).unwrap();
    let second = store.ingest(reply(FOLDERS, &[INBOX], 200, "Re: Budget", "<2@x>", "<1@x>")).unwrap();
    let junk = store.ingest(reply(FOLDERS, &[INBOX], 300, "Re: Budget", "<3@x>", "<1@x>")).unwrap();
    let kept = store.ingest(reply(FOLDERS, &[INBOX], 400, "Re: Budget", "<4@x>", "<1@x>")).unwrap();
    apply(&mut store, Action::Trash, &[first, second]);
    apply(&mut store, Action::MarkJunk, &[junk]);
    for open in [first, second] {
        assert_eq!(store.conversation(open), [first, second, kept], "Junk’s stays out of it");
        assert!(store.is_in_conversation(first, open) && store.is_in_conversation(second, open));
    }
    assert_eq!(store.conversation(junk), [junk, kept]);
    assert_eq!(store.conversation(kept), [kept]);
}

#[test]
fn subjects_reduce_to_what_names_the_conversation() {
    for (subject, base) in [
        ("Re: Fwd: Budget", "budget"),
        ("RE[2]: [ore-dev]  Budget\tplan", "budget plan"),
        ("AW: Antw: SV: tr: Termin", "termin"),
        ("Re (3): no", "re (3): no"),
        ("Réponse: hello", "réponse: hello"),
        ("Re:", ""),
        ("ไม่มี prefix", "ไม่มี prefix"),
    ] {
        assert_eq!(base_subject(subject), base, "{subject:?}");
    }
    assert_eq!(normalize_message_id(" <ABC@Example.COM> "), "abc@example.com");
}

// Search.

#[test]
fn search_looks_in_the_scope_or_where_in_says() {
    let mut store = store();
    let inbox = store.ingest(NewMessage { subject: "Budget".to_owned(), ..new(FOLDERS, &[INBOX], 100) }).unwrap();
    let trashed = store.ingest(NewMessage { subject: "Budget".to_owned(), ..new(FOLDERS, &[TRASH], 200) }).unwrap();
    let work = store.ingest(NewMessage { subject: "Budget".to_owned(), ..new(LABELS, &[L_INBOX], 300) }).unwrap();
    let both =
        store.ingest(NewMessage { subject: "Budget".to_owned(), ..new(LABELS, &[L_SPAM, L_TRASH], 50) }).unwrap();
    let now = at(1_000);
    let mut bodies = BodyTexts::default();
    let search = |input: &str, scope, bodies: &BodyTexts| {
        store.search(&SearchQuery::parse(input), scope, now, &TimeZone::UTC, bodies, ServerHits::default())
    };
    assert_eq!(search("budget", mailbox(INBOX), &bodies), [inbox]);
    assert_eq!(search("budget", Scope::AllMail, &bodies), [work, inbox]);
    assert_eq!(search("budget in:inbox", mailbox(TRASH), &bodies), [work, inbox]);
    assert_eq!(search("budget in:anywhere", mailbox(INBOX), &bodies), [work, trashed, inbox, both]);
    assert!(search("quarterly", Scope::AllInboxes, &bodies).is_empty());
    bodies.insert(inbox, "the quarterly numbers");
    assert_eq!(search("quarterly", Scope::AllInboxes, &bodies), [inbox], "the words of its body, wherever kept");
}

#[test]
fn the_text_revision_moves_only_when_what_search_reads_in_bodies_changes() {
    let mut store = store();
    let text = |store: &MailStore| store.text_revision();
    let before = text(&store);
    let m = add(&mut store, FOLDERS, &[INBOX], 100);
    assert!(text(&store) > before, "a message came");

    let before = text(&store);
    store.apply(&MailIntent::one(Action::MarkRead(true), m), DAY0).unwrap();
    store.apply(&MailIntent::one(Action::Archive, m), DAY0).unwrap();
    assert_eq!(text(&store), before, "read and filed, its text is as it was");
    assert!(store.revision() > before);

    store.set_body(m, Body::text("The quarterly numbers.")).unwrap();
    assert!(text(&store) > before, "its body came");

    let before = text(&store);
    let mut replaced = store.clone();
    replaced.replace(MailStore::new());
    assert!(replaced.text_revision() > before, "another store in its place");
}

// Saving and restoring.

#[test]
fn changes_hold_each_record_as_it_last_stood() {
    let mut store = store();
    let accounts: Vec<(usize, AccountId)> =
        store.take_changes().accounts().map(|record| (record.position, record.account.id)).collect();
    assert_eq!(accounts, [(0, FOLDERS), (1, LABELS)]);
    assert!(store.take_changes().is_empty(), "taken once");

    let m = add(&mut store, FOLDERS, &[INBOX], 100);
    apply(&mut store, Action::MarkRead(true), &[m]);
    apply(&mut store, Action::Flag(true), &[m]);
    store.set_body(m, Body::text("hello")).unwrap();
    let changes = store.take_changes();
    let messages: Vec<&Message> = changes.messages().collect();
    assert_eq!(messages, [store.message(m).unwrap()], "once, as it ended up");
    assert!(messages[0].is_read() && messages[0].is_flagged());
    assert_eq!(changes.bodies().collect::<Vec<_>>(), [(m, &Body::text("hello"))]);
    assert_eq!(changes.removed().count(), 0);
}

#[test]
fn a_restored_store_is_the_store_that_was_saved() {
    let mut store = crate::fixture::demo();
    let saved = saved(&store.take_changes());
    let restored = open_from(saved).unwrap();
    assert!(restored.clone().take_changes().is_empty(), "nothing in it is a change to save");
    assert_eq!(restored.accounts(), store.accounts());
    assert_eq!(restored.mailboxes(), store.mailboxes());
    for scope in [Scope::AllInboxes, Scope::AllSent, Scope::AllMail, Scope::Flagged]
        .into_iter()
        .chain(store.mailboxes().iter().map(|m| Scope::Mailbox(m.id)))
    {
        assert_eq!(restored.messages_in(scope), store.messages_in(scope), "{scope:?}");
        assert_eq!(restored.unread_count(scope), store.unread_count(scope), "{scope:?}");
    }
    for id in store.messages_in(Scope::AllMail).iter().copied() {
        assert_eq!(restored.conversation(id), store.conversation(id), "the conversation of {id:?}");
    }
}

#[test]
fn a_restored_store_numbers_new_mail_after_the_saved() {
    let mut store = store();
    let first = add(&mut store, FOLDERS, &[INBOX], 100);
    let last = add(&mut store, FOLDERS, &[INBOX], 200);
    let mut restored = open_from(saved(&store.take_changes())).unwrap();
    assert_eq!(shown(&restored, mailbox(INBOX)), [last, first]);
    let next = restored.ingest(new(FOLDERS, &[INBOX], 300)).unwrap();
    assert!(next > last);
}

#[test]
fn a_saved_store_naming_a_message_twice_is_refused() {
    let mut store = store();
    let m = add(&mut store, FOLDERS, &[INBOX], 100);
    let mut saved = saved(&store.take_changes());
    saved.messages.push(saved.messages[0].clone());
    assert_eq!(open_from(saved).err(), Some(StoreError::DuplicateMessage(m)));
}

#[test]
fn a_store_put_in_anothers_place_is_newer_than_both() {
    let mut shown = MailStore::new();
    let mut restored = open_from(saved(&store().take_changes())).unwrap();
    for _ in 0..3 {
        restored.ingest(new(FOLDERS, &[INBOX], 100)).unwrap();
    }
    let revisions = (shown.revision(), restored.revision());
    shown.replace(restored);
    assert!(shown.revision() > revisions.0.max(revisions.1));
    assert_eq!(shown.messages_in(mailbox(INBOX)).len(), 3);
}

/// Deletes `messages` for good at `now`, thrown away first, as only what lies in Trash or Junk is.
pub(super) fn delete_forever(store: &mut MailStore, messages: &[MessageId], now: Timestamp) {
    for action in [Action::Trash, Action::DeleteForever] {
        store.apply(&MailIntent::new(action, messages.iter().copied()), now).unwrap();
    }
}

/// A store as it was saved: its messages, and all that is beside them.
#[derive(Clone)]
pub(super) struct Kept {
    pub messages: Vec<SavedMessage>,
    pub beside: Saved,
}

impl From<Saved> for Kept {
    fn from(beside: Saved) -> Self {
        Self { messages: Vec::new(), beside }
    }
}

/// The store that `kept` comes back as.
pub(super) fn open_from(kept: impl Into<Kept>) -> Result<MailStore, StoreError> {
    let kept = kept.into();
    MailStore::restore(kept.beside, kept.messages.into_iter().map(Ok::<_, StoreError>))
}

/// What `changes` saved, as a store would read it back.
pub(super) fn saved(changes: &Changes) -> Kept {
    let message = |m: &Message| SavedMessage {
        id: m.id,
        message: NewMessage::from(m.clone()),
        server: changes.server_copy(m.id).cloned(),
    };
    let beside = Saved {
        accounts: changes.accounts().map(|record| (record.account.clone(), record.mailboxes.clone())).collect(),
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
    Kept { messages: changes.messages().map(message).collect(), beside }
}
