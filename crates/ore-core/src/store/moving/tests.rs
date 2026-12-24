use super::*;
use crate::fixture::{
    self, DAY0, DESIGN, PERSONAL_ARCHIVE, PERSONAL_DRAFTS, PERSONAL_INBOX, PERSONAL_JUNK, PERSONAL_SENT,
    PERSONAL_TRASH, RECEIPTS, RELEASE, WORK_ALL_MAIL, WORK_DRAFTS, WORK_IMPORTANT, WORK_INBOX, WORK_SENT, WORK_SPAM,
    WORK_STARRED, WORK_TRASH,
};
use crate::store::tests::delete_forever;
use crate::{Address, Flags, Labeled, NewMessage};

/// The newest message `mailbox` lists.
fn newest(store: &MailStore, mailbox: MailboxId) -> MessageId {
    store.messages_in(Scope::Mailbox(mailbox))[0]
}

/// What letting go of `message` alone on `to`, carried out of `open`, does.
fn let_go(store: &MailStore, message: MessageId, to: MailboxId, open: MailboxId) -> Option<Action> {
    let intent = store.file_into(&[message], to, Scope::Mailbox(open), &[vec![message]], DAY0)?;
    assert_eq!(intent.messages, [message]);
    Some(intent.action)
}

/// Where `message` is filed once `action` is done to it.
fn filed(store: &MailStore, message: MessageId, action: Action) -> Vec<MailboxId> {
    let mut store = store.clone();
    store.apply(&MailIntent::one(action, message), DAY0).unwrap();
    store.message(message).unwrap().mailboxes.to_vec()
}

#[test]
fn where_mail_lives_in_folders_each_mailbox_does_what_its_role_says() {
    let store = fixture::demo();
    let message = newest(&store, PERSONAL_INBOX);
    let on = |to| let_go(&store, message, to, PERSONAL_INBOX);
    assert_eq!(on(PERSONAL_ARCHIVE), Some(Action::Archive));
    assert_eq!(on(PERSONAL_JUNK), Some(Action::MarkJunk));
    assert_eq!(on(PERSONAL_TRASH), Some(Action::Trash));
    assert_eq!(on(RECEIPTS), Some(Action::Move { to: RECEIPTS, from: Some(PERSONAL_INBOX) }));
    assert_eq!(filed(&store, message, on(RECEIPTS).unwrap()), [RECEIPTS]);

    assert_eq!(on(PERSONAL_INBOX), None, "it is there already");
    assert_eq!(on(PERSONAL_SENT), None);
    assert_eq!(on(PERSONAL_DRAFTS), None);

    let mut junked = store.clone();
    junked.apply(&MailIntent::one(Action::MarkJunk, message), DAY0).unwrap();
    assert_eq!(let_go(&junked, message, PERSONAL_INBOX, PERSONAL_JUNK), Some(Action::MoveToInbox));
}

/// A menu that lists mailboxes and a drag onto one mean the same by each.
#[test]
fn moving_mail_to_a_mailbox_with_a_part_of_its_own_is_the_command_of_that_name() {
    let store = fixture::demo();
    let message = newest(&store, DESIGN);
    let to = |mailbox| store.move_to(&[message], mailbox, Scope::Mailbox(DESIGN)).map(|intent| intent.action);
    assert_eq!(to(WORK_INBOX), Some(Action::MoveToInbox));
    assert_eq!(to(WORK_SPAM), Some(Action::MarkJunk));
    assert_eq!(to(WORK_TRASH), Some(Action::Trash));
    assert_eq!(to(RELEASE), Some(Action::Move { to: RELEASE, from: Some(DESIGN) }));
    for none in [WORK_STARRED, WORK_IMPORTANT, WORK_ALL_MAIL, WORK_SENT, WORK_DRAFTS, MailboxId(999)] {
        assert_eq!(to(none), None, "{none:?}");
    }
    let message = newest(&store, PERSONAL_INBOX);
    let archived = store.move_to(&[message], PERSONAL_ARCHIVE, Scope::Mailbox(PERSONAL_INBOX)).unwrap();
    assert_eq!(archived.action, Action::Archive);
}

#[test]
fn mail_is_offered_no_mailbox_that_would_leave_it_where_it_is() {
    let store = fixture::demo();
    let targets = |rows: &[MessageId], named: &[MessageId]| -> Vec<MailboxId> {
        let named: Vec<&Message> = named.iter().filter_map(|id| store.message(*id)).collect();
        let row: Vec<&Message> = rows.iter().filter_map(|id| store.message(*id)).collect();
        store.move_targets(&named, &[row], DAY0).into_iter().map(|mailbox| mailbox.id).collect()
    };
    let sent = newest(&store, PERSONAL_SENT);
    let offered = targets(&[sent], &[sent]);
    assert!(offered.contains(&RECEIPTS) && offered.contains(&PERSONAL_TRASH));
    assert!(!offered.contains(&PERSONAL_ARCHIVE), "what the person sent has no Inbox to leave");
    assert!(!offered.contains(&PERSONAL_JUNK), "nor is it junk");

    let (received, reply) = answered(&store);
    assert!(targets(&store.conversation_at(received), &[reply]).contains(&WORK_SPAM), "the rest of it can be");
}

#[test]
fn mail_can_be_moved_while_any_mailbox_would_take_it() {
    let store = fixture::demo();
    let can = |ids: &[MessageId]| {
        let messages: Vec<&Message> = ids.iter().filter_map(|id| store.message(*id)).collect();
        let rows: Vec<Vec<&Message>> = messages.iter().map(|&message| vec![message]).collect();
        let can = store.can_move(&messages, &rows, DAY0);
        assert_eq!(can, !store.move_targets(&messages, &rows, DAY0).is_empty(), "{ids:?}");
        can
    };
    let (home, work) = (newest(&store, PERSONAL_INBOX), newest(&store, WORK_INBOX));
    assert!(can(&[home]) && can(&[work]) && can(&[newest(&store, PERSONAL_SENT)]));
    assert!(!can(&[home, work]), "each is moved among its own account's mailboxes");
    assert!(!can(&[]));
}

#[test]
fn where_mail_has_labels_a_label_takes_the_open_mailboxs_place() {
    let store = fixture::demo();
    let message = newest(&store, DESIGN);
    let on = |to| let_go(&store, message, to, DESIGN);
    let moved = on(RELEASE);
    assert_eq!(moved, Some(Action::Move { to: RELEASE, from: Some(DESIGN) }));
    assert_eq!(filed(&store, message, moved.unwrap()).iter().filter(|m| [DESIGN, WORK_INBOX].contains(m)).count(), 0);
    assert_eq!(on(WORK_SPAM), Some(Action::MarkJunk));
    assert_eq!(on(WORK_TRASH), Some(Action::Trash));
    assert_eq!(on(DESIGN), None, "it wears the label already");
    for derived in [WORK_STARRED, WORK_IMPORTANT, WORK_ALL_MAIL, WORK_SENT, WORK_DRAFTS] {
        assert_eq!(on(derived), None, "{derived:?}");
    }
}

#[test]
fn mail_carried_out_of_a_view_across_accounts_leaves_no_label_behind_it() {
    let store = fixture::demo();
    let message = newest(&store, WORK_INBOX);
    let intent = store.file_into(&[message], RELEASE, Scope::AllInboxes, &[vec![message]], DAY0).unwrap();
    assert_eq!(intent.action, Action::Move { to: RELEASE, from: None });
    assert!(!filed(&store, message, intent.action).contains(&WORK_INBOX), "it leaves the Inbox as it moves");
}

#[test]
fn a_mailbox_takes_no_mail_of_another_account_even_among_its_own() {
    let store = fixture::demo();
    let (home, work) = (newest(&store, PERSONAL_INBOX), newest(&store, WORK_INBOX));
    for carried in [vec![work], vec![home, work]] {
        for to in [RECEIPTS, PERSONAL_TRASH, PERSONAL_ARCHIVE] {
            assert_eq!(store.file_into(&carried, to, Scope::AllInboxes, std::slice::from_ref(&carried), DAY0), None);
        }
    }
    assert_eq!(store.file_into(&[], RECEIPTS, Scope::AllInboxes, &[], DAY0), None, "nothing is carried");
    assert_eq!(
        store.file_into(&[home], MailboxId(999), Scope::AllInboxes, &[vec![home]], DAY0),
        None,
        "no such mailbox"
    );
}

#[test]
fn what_nothing_would_come_of_is_not_taken() {
    let mut store = fixture::demo();
    // The person's own mail in Sent stays there as it is archived, so Archive does nothing to it.
    let sent = newest(&store, PERSONAL_SENT);
    assert_eq!(let_go(&store, sent, PERSONAL_ARCHIVE, PERSONAL_SENT), None);
    // One already there among others that aren't goes along.
    let pair = [newest(&store, PERSONAL_INBOX), store.messages_in(Scope::Mailbox(PERSONAL_INBOX))[1]];
    store.apply(&MailIntent::one(Action::Trash, pair[0]), DAY0).unwrap();
    let intent = store.file_into(&pair, PERSONAL_TRASH, Scope::AllMail, &[pair.to_vec()], DAY0).unwrap();
    assert_eq!((intent.action, intent.messages), (Action::Trash, pair.to_vec()));
}

#[test]
fn trash_takes_the_whole_conversation_and_a_folder_leaves_what_was_never_in_the_inbox() {
    let store = fixture::demo();
    let sent = store
        .messages_in(Scope::Mailbox(WORK_SENT))
        .iter()
        .copied()
        .find(|id| store.conversation_at(*id).len() > 1)
        .expect("the person answered a conversation");
    let conversation = store.conversation_at(sent);
    let carried: Vec<MessageId> = conversation.iter().copied().filter(|id| *id != sent).collect();
    let whole = [conversation.clone()];
    let into = |to| store.file_into(&carried, to, Scope::Mailbox(WORK_INBOX), &whole, DAY0).unwrap().messages;
    let mut thrown = into(WORK_TRASH);
    thrown.sort_unstable();
    let mut all = conversation.clone();
    all.sort_unstable();
    assert_eq!(thrown, all, "the person’s replies go with it");
    assert_eq!(into(RELEASE), carried);
}

/// A conversation the person answered: what they were written, in the Inbox, and their reply, in
/// Sent.
fn answered(store: &MailStore) -> (MessageId, MessageId) {
    let received = newest(store, WORK_IMPORTANT);
    let conversation = store.conversation_at(received);
    let sent = store.messages_in(Scope::Mailbox(WORK_SENT));
    let reply = conversation.into_iter().find(|id| sent.contains(id)).expect("the person answered it");
    assert!(store.message(received).unwrap().mailboxes.contains(&WORK_INBOX));
    (received, reply)
}

#[test]
fn moving_or_junking_a_conversation_from_its_reply_in_sent_takes_it_out_of_the_inbox() {
    let (received, reply) = answered(&fixture::demo());
    for action in [Action::MarkJunk, Action::Move { to: RELEASE, from: None }] {
        let mut store = fixture::demo();
        let reached = store.reach(&action, &[reply], &[store.conversation_at(reply)]);
        store.apply(&MailIntent::new(action.clone(), reached), DAY0).unwrap();
        let filed = |id| store.message(id).unwrap().mailboxes.to_vec();
        assert!(!filed(received).contains(&WORK_INBOX), "{action:?} leaves none of it in the Inbox");
        assert!(!filed(reply).contains(&WORK_SPAM), "{action:?}: what the person wrote is no junk");
        assert!(filed(reply).contains(&WORK_SENT));
    }
}

#[test]
fn where_mail_has_labels_moving_it_out_of_sent_or_drafts_leaves_it_there_too() {
    let store = fixture::demo();
    for own in [WORK_SENT, WORK_DRAFTS] {
        let message = newest(&store, own);
        let moved = let_go(&store, message, RELEASE, own).unwrap();
        let filed = filed(&store, message, moved);
        assert!(filed.contains(&RELEASE) && filed.contains(&own), "Gmail never takes {own:?} off: {filed:?}");
    }
}

/// Whether `message` lies in `mailbox`, among others or alone.
fn is_in(store: &MailStore, message: MessageId, mailbox: MailboxId) -> bool {
    store.message(message).unwrap().mailboxes.contains(&mailbox)
}

/// Brings the conversation of `row` back to the Inbox, done to `row` alone.
fn bring_back(store: &mut MailStore, row: MessageId) {
    let reached = store.reach(&Action::MoveToInbox, &[row], &[store.conversation_at(row)]);
    store.apply(&MailIntent::new(Action::MoveToInbox, reached), DAY0).unwrap();
}

#[test]
fn a_conversation_thrown_away_comes_back_whole_and_the_persons_replies_to_sent() {
    let mut store = fixture::demo();
    let (received, reply) = answered(&store);
    let whole = store.conversation_at(received);
    for thrown in [Action::Trash, Action::MarkJunk] {
        store.apply(&MailIntent::new(thrown.clone(), whole.iter().copied()), DAY0).unwrap();
        bring_back(&mut store, received);
        assert!(whole.iter().all(|id| store.discarded(store.message(*id).unwrap()).is_none()), "{thrown:?}");
        assert!(is_in(&store, received, WORK_INBOX) && is_in(&store, reply, WORK_SENT), "{thrown:?}");
        assert!(!is_in(&store, reply, WORK_INBOX), "{thrown:?}: what the person wrote never came in");
    }
}

#[test]
fn where_mail_has_labels_a_conversation_kept_comes_back_from_the_persons_reply_in_sent_too() {
    let mut store = fixture::demo();
    let (received, reply) = answered(&store);
    let whole = store.conversation_at(received);
    store.apply(&MailIntent::new(Action::Archive, whole), DAY0).unwrap();
    bring_back(&mut store, reply);
    assert!(is_in(&store, received, WORK_INBOX) && !is_in(&store, reply, WORK_INBOX));
}

#[test]
fn where_mail_lives_in_folders_what_the_person_wrote_goes_back_to_sent_and_drafts() {
    let mut store = fixture::demo();
    let received = newest(&store, PERSONAL_INBOX);
    let own = Address::email(&store.account(store.message(received).unwrap().account).unwrap().email);
    let wrote = |remote, mailbox, flags| NewMessage {
        from: own.clone().into(),
        to: [Address::email("ploy@elsewhere.example")].into(),
        mailboxes: vec![mailbox],
        flags,
        ..answering(&store, received, remote, 10)
    };
    let (sent, draft) = (wrote("sent", PERSONAL_SENT, Flags::SEEN), wrote("draft", PERSONAL_DRAFTS, Flags::DRAFT));
    let (sent, draft) = (store.ingest(sent).unwrap(), store.ingest(draft).unwrap());
    let filed = |store: &MailStore| [received, sent, draft].map(|id| store.message(id).unwrap().mailboxes.to_vec());
    let homes = [vec![PERSONAL_INBOX], vec![PERSONAL_SENT], vec![PERSONAL_DRAFTS]];

    store.apply(&MailIntent::new(Action::Trash, [received, sent, draft]), DAY0).unwrap();
    assert_eq!(filed(&store), [vec![PERSONAL_TRASH], vec![PERSONAL_TRASH], vec![PERSONAL_TRASH]]);
    bring_back(&mut store, received);
    assert_eq!(filed(&store), homes);

    store.apply(&MailIntent::new(Action::MoveToInbox, [received, sent, draft]), DAY0).unwrap();
    assert_eq!(filed(&store), homes, "nor does it leave them while it is kept");
}

/// It came to the Inbox as any mail to them does.
#[test]
fn what_the_person_sent_themselves_comes_back_to_the_inbox() {
    let mut store = fixture::demo();
    let first = newest(&store, WORK_INBOX);
    let own = Address::email(&store.account(store.message(first).unwrap().account).unwrap().email);
    let note = NewMessage {
        from: own.clone().into(),
        to: [own].into(),
        mailboxes: vec![WORK_INBOX, WORK_SENT],
        ..answering(&store, first, "note", 10)
    };
    let note = store.ingest(note).unwrap();
    for out in [Action::Trash, Action::Archive] {
        store.apply(&MailIntent::one(out.clone(), note), DAY0).unwrap();
        assert!(!is_in(&store, note, WORK_INBOX));
        store.apply(&MailIntent::one(Action::MoveToInbox, note), DAY0).unwrap();
        assert!(is_in(&store, note, WORK_INBOX) && is_in(&store, note, WORK_SENT), "{out:?}");
    }
}

/// Under a label, a conversation shows by any message that wears it: moved out of it, all of it is.
#[test]
fn a_move_out_of_a_mailbox_takes_all_that_is_in_it() {
    let mut store = fixture::demo();
    let (received, reply) = answered(&store);
    let whole = [store.conversation_at(received)];
    let label = Action::Labels { add: vec![DESIGN], remove: Vec::new() };
    store.apply(&MailIntent::new(label, [received, reply]), DAY0).unwrap();
    let reached = store.reach(&Action::Move { to: RELEASE, from: Some(DESIGN) }, &[received], &whole);
    assert!(reached.contains(&reply), "{reached:?}");
}

#[test]
fn a_flag_goes_on_the_newest_message_of_what_shows_none_and_comes_off_all_that_have_one() {
    let mut store = fixture::demo();
    let (received, _) = answered(&store);
    let whole = store.conversation_at(received);
    let (oldest, newest) = (whole[0], *whole.last().unwrap());
    store.apply(&MailIntent::new(Action::Flag(false), whole.clone()), DAY0).unwrap();
    let reach = |store: &MailStore, on| store.reach(&Action::Flag(on), &[received], std::slice::from_ref(&whole));
    assert_eq!(reach(&store, true), [newest]);
    assert!(reach(&store, false).is_empty());

    store.apply(&MailIntent::one(Action::Flag(true), oldest), DAY0).unwrap();
    assert!(reach(&store, true).is_empty(), "the conversation shows one already");
    assert_eq!(reach(&store, false), [oldest]);
}

/// As Gmail has it: the message that would be new to the person, not what they wrote after it.
#[test]
fn marking_a_conversation_unread_goes_on_the_newest_message_that_came_and_reading_it_on_all() {
    let mut store = fixture::demo();
    let first = newest(&store, WORK_INBOX);
    let own = Address::email(&store.account(store.message(first).unwrap().account).unwrap().email);
    let came = store.ingest(answering(&store, first, "came", 10)).unwrap();
    let wrote = |remote, after, mailbox| NewMessage {
        from: own.clone().into(),
        mailboxes: vec![mailbox],
        ..answering(&store, first, remote, after)
    };
    let (reply, draft) = (wrote("reply", 20, WORK_SENT), wrote("draft", 30, WORK_DRAFTS));
    let (reply, draft) = (store.ingest(reply).unwrap(), store.ingest(draft).unwrap());
    let whole = store.conversation_at(first);
    assert!([came, reply, draft].iter().all(|id| whole.contains(id)));
    let reach = |store: &MailStore, read, row: &[MessageId]| {
        store.reach(&Action::MarkRead(read), &row[..1], std::slice::from_ref(&row.to_vec()))
    };
    assert_eq!(reach(&store, true, &whole), whole);
    assert!(reach(&store, false, &whole).is_empty(), "it reads unread already");

    store.apply(&MailIntent::new(Action::MarkRead(true), whole.iter().copied()), DAY0).unwrap();
    assert_eq!(reach(&store, false, &whole), [came]);
    assert_eq!(reach(&store, false, &[reply, draft]), [reply], "none of it came to them");
    assert_eq!(reach(&store, false, &[draft]), [draft]);
}

#[test]
fn marking_a_conversation_important_leaves_its_drafts_out_unless_it_is_all_drafts() {
    let mut store = fixture::demo();
    let (received, reply) = answered(&store);
    let draft = NewMessage { mailboxes: vec![WORK_DRAFTS], ..answering(&store, received, "draft", 90) };
    let draft = store.ingest(draft).unwrap();
    let whole = store.conversation_at(received);
    let reach = |on, row: &[MessageId]| store.reach(&Action::MarkImportant(on), &row[..1], &[row.to_vec()]);
    let marked = reach(true, &whole);
    assert!(marked.contains(&received) && marked.contains(&reply) && !marked.contains(&draft));
    assert_eq!(reach(true, &[draft]), [draft]);
    assert_eq!(reach(false, &whole), whole, "taken off wherever it is");
}

/// A label put on a conversation goes on no draft of it, so one that wears none holds no tick back,
/// and one that wears a label its row shows has it taken off with the rest.
#[test]
fn a_label_goes_on_all_of_a_conversation_but_its_drafts_and_comes_off_all_that_wears_it() {
    let mut store = fixture::demo();
    let (received, reply) = answered(&store);
    let draft = NewMessage { mailboxes: vec![WORK_DRAFTS], ..answering(&store, received, "draft", 90) };
    let draft = store.ingest(draft).unwrap();
    let whole = store.conversation_at(received);
    let label = |store: &mut MailStore, row: &[MessageId], action: Action| -> Vec<MessageId> {
        let reached = store.reach(&action, &row[..1], &[row.to_vec()]);
        store.apply(&MailIntent::new(action, reached.clone()), DAY0).unwrap();
        reached
    };
    let ticked = |store: &MailStore, row: &[MessageId]| -> Labeled {
        let row = row.iter().filter_map(|id| store.message(*id)).collect();
        store.labels_for(&[row]).into_iter().find(|(label, _)| label.id == RELEASE).unwrap().1
    };
    let on = || Action::Labels { add: vec![RELEASE], remove: Vec::new() };
    let off = || Action::Labels { add: Vec::new(), remove: vec![RELEASE] };

    assert_eq!(ticked(&store, &whole), Labeled::No);
    let labelled = label(&mut store, &whole, on());
    assert!(labelled.contains(&received) && labelled.contains(&reply) && !labelled.contains(&draft));
    assert_eq!(labelled.len(), whole.len() - 1);
    assert_eq!(ticked(&store, &whole), Labeled::Every, "the draft takes none");

    store.apply(&MailIntent::one(on(), draft), DAY0).unwrap();
    assert_eq!(label(&mut store, &whole, off()), whole, "the draft's too");
    assert_eq!(ticked(&store, &whole), Labeled::No);

    assert_eq!(label(&mut store, &[draft], on()), [draft], "a row that is all draft takes it");
    assert_eq!(ticked(&store, &whole), Labeled::Some, "the draft's alone, as the row shows");
    assert_eq!(label(&mut store, &whole, off()), [draft], "only what wears it changes");
}

/// A server's older mail of a conversation goes where the rest of it went, but for what came after
/// the person sent it there.
#[test]
fn what_is_brought_of_a_conversation_goes_where_the_rest_of_it_went_but_for_what_came_since() {
    let store = fixture::demo();
    let (received, _) = answered(&store);
    let whole = store.conversation_at(received);
    let of_the_inbox = |store: &MailStore| -> Vec<MessageId> {
        let inbox = |id: &MessageId| store.message(*id).unwrap().mailboxes.contains(&WORK_INBOX);
        whole.iter().copied().filter(inbox).collect()
    };
    let mut labelled = store.clone();
    let on = Action::Labels { add: vec![RELEASE], remove: Vec::new() };
    labelled.apply(&MailIntent::new(on, whole.clone()), DAY0).unwrap();
    let last = whole.iter().map(|id| store.message(*id).unwrap().received).max().unwrap();
    let before = store.message(whole[0]).unwrap().received;
    let brought = |store: &MailStore, action: Action, at| {
        store.reach_brought(&action, &whole, &Seen { at, newest: Some(at), held: BTreeSet::new() })
    };

    assert_eq!(brought(&store, Action::Archive, last), of_the_inbox(&store));
    assert_eq!(brought(&store, Action::MarkRead(true), last), whole);
    assert_eq!(brought(&store, Action::MarkRead(true), before), [whole[0]], "the rest came since");
    let label = |add: &[_], remove: &[_]| Action::Labels { add: add.to_vec(), remove: remove.to_vec() };
    assert_eq!(brought(&labelled, label(&[], &[RELEASE]), last), whole, "a label taken off is off all of it");
    assert!(brought(&store, label(&[RELEASE], &[]), last).is_empty(), "one put on went on what was here");
    for takes_one in [Action::MarkRead(false), Action::Flag(true), Action::MarkImportant(true)] {
        assert!(brought(&store, takes_one.clone(), last).is_empty(), "{takes_one:?}");
    }

    assert!(brought(&store, Action::MoveToInbox, last).is_empty(), "one message in the Inbox keeps it there");
}

/// A message `remote` answering `answered`, from someone else and unread, that comes `after` seconds
/// after it.
fn answering(store: &MailStore, answered: MessageId, remote: &str, after: i64) -> NewMessage {
    let answered = store.message(answered).unwrap().clone();
    NewMessage {
        from: Address::email("ploy@elsewhere.example").into(),
        received: Timestamp::from_second(answered.received.as_second() + after).unwrap(),
        flags: Flags::empty(),
        in_reply_to: answered.message_id.clone(),
        message_id: Some(format!("<{remote}@example.com>").into()),
        ..answered.into()
    }
}

/// An answer that had come but wasn't here yet when the person filed the conversation is still news
/// to them, unless they read it elsewhere, whatever they wrote in it themselves meanwhile.
#[test]
fn an_answer_on_its_way_when_a_conversation_was_filed_isnt_filed_unseen() {
    let mut store = fixture::demo();
    let first = newest(&store, WORK_INBOX);
    let first = store.ingest(answering(&store, first, "first", 10)).unwrap();
    let theirs = store.message(first).unwrap().clone();
    let second = |after| Timestamp::from_second(theirs.received.as_second() + after).unwrap();
    let own = Address::email(&store.account(theirs.account).unwrap().email);
    let draft = NewMessage { from: own.into(), ..answering(&store, first, "own", 40) };
    store.ingest(draft).unwrap();

    let seen = store.seen_of(theirs.thread, second(60));
    assert_eq!((seen.at, seen.newest), (second(60), Some(theirs.received)), "the newest from someone else");
    let answer = store.ingest(answering(&store, first, "on-its-way", 30)).unwrap();
    assert_eq!(store.message(answer).unwrap().thread, theirs.thread);
    assert_eq!(store.reach_brought(&Action::Archive, &[answer], &seen), []);
    assert_eq!(store.reach_brought(&Action::MarkRead(true), &[answer], &seen), [], "nor read unseen");
    store.apply(&MailIntent::one(Action::MarkRead(true), answer), DAY0).unwrap();
    assert_eq!(store.reach_brought(&Action::Archive, &[answer], &seen), [answer], "read elsewhere");
    let before = Seen { at: second(10), ..seen };
    assert_eq!(store.reach_brought(&Action::Archive, &[answer], &before), [], "it came after");
}

/// A server that names a message anew as it is moved brings it back as another: what was done to it
/// here isn't done again where the person has moved it since.
#[test]
fn a_message_filed_and_moved_back_elsewhere_isnt_filed_again() {
    let mut store = fixture::demo();
    let first = newest(&store, WORK_INBOX);
    let moved = store.ingest(answering(&store, first, "moved", 10)).unwrap();
    let theirs = store.message(moved).unwrap();
    let seen = store.seen_of(theirs.thread, theirs.received);
    let anew = answering(&store, first, "moved", 10);
    delete_forever(&mut store, &[moved], DAY0);
    let anew = store.ingest(anew).unwrap();
    assert_eq!(store.reach_brought(&Action::Archive, &[anew], &seen), []);
    let lacked = store.ingest(answering(&store, first, "lacked", 5)).unwrap();
    assert_eq!(store.reach_brought(&Action::Archive, &[lacked], &seen), [lacked]);
}
