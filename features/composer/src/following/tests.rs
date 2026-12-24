use ore_core::{
    AccountEdit, AccountId, Action, Answer, Draft, MailIntent, MailboxRole, Prefill, RemoteMailbox, RemoteMailboxId,
    SenderAlias, fixture,
};

use super::*;
use crate::asking::ask;
use crate::leaving::{close, let_go, send};
use crate::start::{Original, Request};
use crate::tests::{Host, added, message};
use crate::{leave_all, open, poll};

/// Opens a new message to someone from `from` of `account`, its own address when `None`.
fn writing(host: &mut Host, account: AccountId, from: Option<&str>) -> ComposerId {
    let to = Draft::addresses("ploy@ore.example");
    let prefill = Prefill { account: Some(account), from: from.map(str::to_owned), to, ..Prefill::default() };
    assert!(open(host, Request::New(Box::new(prefill))));
    host.dock.composers().last().expect("opened").id
}

fn draft(host: &Host, id: ComposerId) -> &Draft {
    &host.dock.writing(id).expect("writing").draft
}

fn asked(host: &Host, id: ComposerId) -> Option<&Asking> {
    host.dock.composer(id)?.questions.asked()
}

/// The alert composer `id` shows: its title and message.
fn said(host: &Host, id: ComposerId) -> (&str, &str) {
    match asked(host, id) {
        Some(Asking::Alert(Alert { title, message, .. })) => (title, message),
        other => panic!("no alert but {other:?}"),
    }
}

#[test]
fn a_message_from_an_account_removed_moves_to_one_that_stays_kept_at_once_and_says_so() {
    let mut host = Host::new();
    let id = writing(&mut host, fixture::WORK, None);
    save(&mut host, id);
    let kept = host.store.draft_message(&draft(&host, id).id).expect("kept in Work");

    account_removed(&mut host, fixture::WORK);
    host.store.remove_account(fixture::WORK).unwrap();
    let moved = draft(&host, id);
    assert_eq!((moved.account, moved.from.as_str()), (fixture::PERSONAL, "nok@example.com"));
    assert_eq!(host.saves, 2, "kept at once where it went");
    assert_eq!(host.store.draft_message(&moved.id), Some(kept), "the same draft, now in Personal's Drafts");
    assert_eq!(host.store.message(kept).unwrap().account, fixture::PERSONAL);
    assert_eq!(
        said(&host, id),
        (
            "Account Removed",
            "The account this message was from has been removed. It will be sent from nok@example.com instead."
        )
    );
}

#[test]
fn what_gets_ready_to_answer_a_message_of_an_account_removed_closes() {
    let mut host = Host::new();
    let lunch = message(&host.store, "lunch@example.org");
    let going = host.store.message(lunch).unwrap().account;
    let staying = writing(&mut host, going, None);
    assert!(open(&mut host, Request::Answer(lunch, Answer::Reply)));
    assert_eq!(host.dock.composers().len(), 2);

    account_removed(&mut host, going);
    let [left] = host.dock.composers() else { panic!("the reply closes") };
    assert_eq!(left.id, staying, "what was written moves instead");
}

#[test]
fn what_was_typed_ahead_of_an_answer_outlives_the_account_of_its_message() {
    let mut host = Host::new();
    let lunch = message(&host.store, "lunch@example.org");
    let going = host.store.message(lunch).unwrap().account;
    assert!(open(&mut host, Request::Answer(lunch, Answer::Reply)));
    let id = host.dock.composers()[0].id;
    host.dock.ahead_mut(id).unwrap().insert("Friday works");

    account_removed(&mut host, going);
    host.store.remove_account(going).unwrap();
    let kept = draft(&host, id);
    assert!(kept.text.starts_with("Friday works"), "{:?}", kept.text);
    assert_ne!(kept.account, going);
    assert!(kept.enclosure.is_none() && kept.in_reply_to.is_none(), "what it answered is gone");
    assert!(host.store.draft_message(&kept.id).is_some(), "kept at once where it went");
    assert_eq!(said(&host, id).0, "Account Removed");
}

#[test]
fn with_no_account_left_a_message_is_kept_nowhere_until_one_is_added() {
    let mut host = Host::new();
    host.store.remove_account(fixture::WORK).unwrap();
    let id = writing(&mut host, fixture::PERSONAL, None);
    account_removed(&mut host, fixture::PERSONAL);
    host.store.remove_account(fixture::PERSONAL).unwrap();
    assert_eq!(
        said(&host, id),
        (
            "Account Removed",
            "The account this message was from has been removed, and there’s no other to send it from or keep it in."
        )
    );
    assert!(!is_kept_somewhere(&host, id));
    leave_all(&mut host);
    assert_eq!(host.saves, 0, "nowhere to keep it");
    assert!(!follow_accounts(&mut host), "nowhere to go");

    crate::asking::stop_asking(&mut host, id);
    close(&mut host, id);
    assert!(matches!(asked(&host, id), Some(Asking::Close)), "closing it unkept asks first");

    added(&mut host, 8, false);
    assert!(!follow_accounts(&mut host), "an account added doesn't take it while it has no Drafts");
    let ploy = added(&mut host, 9, true);
    assert!(follow_accounts(&mut host));
    let moved = draft(&host, id);
    assert_eq!((moved.account, moved.from.as_str()), (ploy, "ploy9@ore.example"));
    assert_eq!(host.saves, 1, "kept in the account added");
    assert!(asked(&host, id).is_none(), "nothing left to ask");
    assert!(!follow_accounts(&mut host), "once");
}

#[test]
fn an_address_its_account_no_longer_sends_from_gives_way_to_the_accounts_own_and_says_so() {
    let mut host = Host::new();
    let aliases = vec![SenderAlias::new("hello@example.com")];
    host.store.edit_account(fixture::PERSONAL, AccountEdit::Aliases(aliases)).unwrap();
    let id = writing(&mut host, fixture::PERSONAL, Some("hello@example.com"));
    assert_eq!(draft(&host, id).from, "hello@example.com");
    assert!(!follow_accounts(&mut host), "nothing gone");

    host.store.edit_account(fixture::PERSONAL, AccountEdit::Aliases(Vec::new())).unwrap();
    assert!(follow_accounts(&mut host));
    let moved = draft(&host, id);
    assert_eq!((moved.account, moved.from.as_str()), (fixture::PERSONAL, "nok@example.com"));
    assert_eq!(host.saves, 1);
    assert_eq!(
        said(&host, id),
        (
            "From Address Unavailable",
            "hello@example.com is no longer one of this account’s addresses. The message will be sent from \
             nok@example.com instead."
        )
    );
    assert!(!follow_accounts(&mut host), "said once");
    assert_eq!(host.saves, 1);
}

#[test]
fn a_message_gone_on_with_from_an_address_gone_meanwhile_says_where_it_goes_from_now() {
    let mut host = Host::new();
    let aliases = vec![SenderAlias::new("hello@example.com")];
    host.store.edit_account(fixture::PERSONAL, AccountEdit::Aliases(aliases)).unwrap();
    let id = writing(&mut host, fixture::PERSONAL, Some("hello@example.com"));
    let written = draft(&host, id).clone();
    save(&mut host, id);
    close(&mut host, id);
    let kept = host.store.draft_message(&written.id).expect("kept in Drafts");
    host.store.edit_account(fixture::PERSONAL, AccountEdit::Aliases(Vec::new())).unwrap();

    // From Drafts, and back from the outbox.
    assert!(open(&mut host, Request::Edit(kept)));
    let edited = host.dock.composers().last().unwrap().id;
    assert_eq!(draft(&host, edited).from, "nok@example.com");
    assert_eq!(said(&host, edited).0, "From Address Unavailable");
    host.dock.remove(edited);
    crate::go_on(&mut host, written);
    let back = host.dock.composers().last().unwrap().id;
    assert_eq!(draft(&host, back).from, "nok@example.com");
    assert_eq!(said(&host, back).0, "From Address Unavailable");
}

#[test]
fn a_message_written_before_its_accounts_drafts_is_listed_is_kept_there_once_it_is() {
    let mut host = Host::new();
    let ploy = added(&mut host, 8, false);
    let id = writing(&mut host, ploy, None);
    host.dock.writing_mut(id).unwrap().edit_mut(crate::Field::Subject).replace_text("Plans".to_owned());
    host.dock.writing_mut(id).unwrap().typed(crate::Field::Subject, 1.0);
    assert!(!poll(&mut host, 10.0), "nothing changed that shows");
    assert_eq!((host.saves, host.dock.next_due()), (0, None), "there is nowhere yet, and no use trying again");

    let listed = [("INBOX", MailboxRole::Inbox), ("DRAFT", MailboxRole::Drafts)];
    let listed = listed.map(|(name, role)| RemoteMailbox::new(RemoteMailboxId::new(name), role, name));
    host.store.replace_mailboxes(ploy, listed.to_vec()).unwrap();
    assert!(follow_accounts(&mut host));
    assert_eq!(host.saves, 1, "it isn't left for the person to edit it again");
    close(&mut host, id);
    assert!(host.dock.is_empty());
    let kept = host
        .store
        .messages_in(ore_core::Scope::AllMail)
        .iter()
        .any(|&message| host.store.draft(message).is_some_and(|draft| draft.subject == "Plans"));
    assert!(kept, "nor lost with its composer");
    assert!(!follow_accounts(&mut host));
}

#[test]
fn a_message_sent_from_an_account_with_no_drafts_goes_without_being_kept_there() {
    let mut host = Host::new();
    let ploy = added(&mut host, 8, false);
    let id = writing(&mut host, ploy, None);
    let written = host.dock.writing_mut(id).unwrap();
    written.draft.subject = "Plans".to_owned();
    written.draft.text = "Friday?".to_owned();
    crate::leaving::send(&mut host, id);
    assert_eq!(host.sent.len(), 1);
    assert_eq!(host.saves, 0, "nor is the person told it couldn't be");
}

#[test]
fn a_message_kept_nowhere_is_kept_once_the_person_sends_it_from_an_account_with_a_drafts() {
    let mut host = Host::new();
    let ploy = added(&mut host, 8, false);
    let id = writing(&mut host, ploy, None);
    host.dock.writing_mut(id).unwrap().edit_mut(crate::Field::Subject).replace_text("Plans".to_owned());
    host.dock.writing_mut(id).unwrap().typed(crate::Field::Subject, 1.0);
    poll(&mut host, 10.0);
    assert_eq!(host.saves, 0, "nowhere yet");

    let personal = host.store.account(fixture::PERSONAL).unwrap().clone();
    host.dock.writing_mut(id).unwrap().send_from(&personal, &personal.email, 11.0);
    assert!(poll(&mut host, 12.0));
    assert_eq!(host.saves, 1, "as any change is, without waiting for an account to change");
}

#[test]
fn a_forward_whose_original_goes_with_its_account_waits_for_its_files_no_longer() {
    let mut host = Host::new();
    let lunch = message(&host.store, "lunch@example.org");
    let going = host.store.message(lunch).unwrap().account;
    assert!(open(&mut host, Request::Answer(lunch, Answer::Reply)));
    let id = host.dock.composers()[0].id;
    crate::read(&mut host, id, Original { text: Some("Lunch?".to_owned()), ..Original::default() });
    crate::answering::switch(&mut host, id, Answer::Forward, 1.0);
    assert!(host.dock.composers()[0].awaits_files());

    account_removed(&mut host, going);
    host.store.remove_account(going).unwrap();
    let (title, message) = said(&host, id);
    assert_eq!(title, "Account Removed");
    assert!(message.ends_with("It goes without the files of the message it forwards."), "{message}");
    let written = host.dock.writing_mut(id).unwrap();
    written.edit_mut(crate::Field::To).replace_text("ploy@ore.example".to_owned());
    written.typed(crate::Field::To, 2.0);
    assert!(!host.dock.is_preparing(id) && host.dock.can_send(id), "nothing more is to come");
}

/// Opens a new message, kept as a draft, which then leaves Drafts: sent or deleted on the person's
/// phone, say.
fn kept_and_gone(host: &mut Host) -> ComposerId {
    let id = writing(host, fixture::PERSONAL, None);
    save(host, id);
    let kept = draft(host, id).id.clone();
    host.store.discard_draft(&kept, None, fixture::DAY0);
    id
}

#[test]
fn a_draft_that_left_drafts_elsewhere_isnt_sent_before_the_person_goes_on_with_it() {
    let mut host = Host::new();
    let elsewhere = writing(&mut host, fixture::PERSONAL, None);
    save(&mut host, elsewhere);
    assert!(!follow_drafts(&mut host), "it is where it was kept");
    let id = kept_and_gone(&mut host);
    send(&mut host, id);
    assert!(host.sent.is_empty(), "it may have been sent already");
    assert!(matches!(asked(&host, id), Some(Asking::Left)));
    send(&mut host, id);
    assert!(host.sent.is_empty(), "however often they press Send");

    go_on_anyway(&mut host, id);
    assert!(asked(&host, id).is_none());
    assert!(host.store.draft_message(&draft(&host, id).id).is_some(), "back in Drafts at once");
    assert!(!follow_drafts(&mut host), "and there to stay");
    // It says nothing, which Send asks about in turn.
    crate::leaving::go(&mut host, id, crate::leaving::Going::Now, crate::leaving::Asked::Anyway);
    assert_eq!(host.sent.len(), 1);
}

#[test]
fn a_draft_that_left_drafts_elsewhere_is_put_back_by_no_clock_and_closes_for_good() {
    let mut host = Host::new();
    let id = kept_and_gone(&mut host);
    let kept = draft(&host, id).id.clone();
    host.dock.writing_mut(id).unwrap().insert("On my way", 1.0);
    assert!(poll(&mut host, 60.0), "it asks");
    assert!(matches!(asked(&host, id), Some(Asking::Left)));
    assert!(!poll(&mut host, 120.0), "once");
    assert_eq!((host.saves, host.store.draft_message(&kept)), (1, None), "not put back unasked");

    let_go(&mut host, id);
    assert!(host.dock.is_empty());
    assert_eq!(host.store.draft_message(&kept), None);
}

#[test]
fn quitting_keeps_what_was_written_since_a_draft_left_and_nothing_else() {
    let mut host = Host::new();
    let (unchanged, changed) = (kept_and_gone(&mut host), kept_and_gone(&mut host));
    assert!(follow_drafts(&mut host));
    host.dock.writing_mut(changed).unwrap().insert("On my way", 1.0);
    let [unchanged, changed] = [unchanged, changed].map(|id| draft(&host, id).id.clone());
    leave_all(&mut host);
    assert_eq!(host.store.draft_message(&unchanged), None, "it was dealt with where it was sent or deleted");
    assert!(host.store.draft_message(&changed).is_some(), "what was written here is only here");
}

#[test]
fn a_draft_emptied_before_it_left_drafts_has_nothing_to_ask_about() {
    let mut host = Host::new();
    let id = kept_and_gone(&mut host);
    let writing = host.dock.writing_mut(id).unwrap();
    *writing.edit_mut(crate::writing::Field::To) = rune::TextEdit::new(String::new());
    writing.typed(crate::writing::Field::To, 1.0);
    assert!(!draft(&host, id).has_content());
    assert!(!follow_drafts(&mut host));
    assert!(asked(&host, id).is_none());
}

/// Thrown away from the list, a draft being written is asked about too, wherever its account keeps
/// what is in Trash, and Undo settles the question.
#[test]
fn a_draft_thrown_away_here_is_asked_about_and_gone_on_with_once_that_is_undone() {
    for account in [fixture::PERSONAL, fixture::WORK] {
        let mut host = Host::new();
        let id = writing(&mut host, account, None);
        save(&mut host, id);
        let kept = host.dock.writing(id).unwrap().filed.unwrap();
        let undo = host.store.apply(&MailIntent::one(Action::Trash, kept), fixture::DAY0).unwrap();
        assert!(follow_drafts(&mut host));
        assert!(matches!(asked(&host, id), Some(Asking::Left)));
        host.dock.writing_mut(id).unwrap().insert("On my way", 1.0);
        assert!(!poll(&mut host, 60.0));
        assert!(!host.store.is_draft(kept), "no clock takes it out of Trash");

        host.store.undo(&undo, fixture::DAY0);
        assert!(follow_drafts(&mut host));
        assert!(asked(&host, id).is_none(), "there is nothing to ask any more");
        let written = host.store.draft(kept).unwrap();
        assert!(written.plain().contains("On my way"), "what was written meanwhile is kept");
        assert!(!follow_drafts(&mut host));
    }
}

/// Emptied and closed, a composer throws its draft away for good, but not one already in Trash.
#[test]
fn closing_an_emptied_message_leaves_its_draft_in_trash_there() {
    let mut host = Host::new();
    let id = writing(&mut host, fixture::WORK, None);
    save(&mut host, id);
    let kept = host.dock.writing(id).unwrap().filed.unwrap();
    host.store.apply(&MailIntent::one(Action::Trash, kept), fixture::DAY0).unwrap();
    let writing = host.dock.writing_mut(id).unwrap();
    *writing.edit_mut(crate::writing::Field::To) = rune::TextEdit::new(String::new());
    writing.typed(crate::writing::Field::To, 1.0);
    assert!(!follow_drafts(&mut host), "nothing to ask about");
    close(&mut host, id);
    assert!(host.dock.is_empty());
    assert!(host.store.message(kept).is_some_and(|message| host.store.is_discarded(message)));
}

/// One question at a time: the one a composer asks already waits for its answer first.
#[test]
fn a_composer_asking_something_asks_about_its_draft_after() {
    let mut host = Host::new();
    let id = kept_and_gone(&mut host);
    ask(&mut host, id, Asking::Discard);
    assert!(!follow_drafts(&mut host));
    assert!(matches!(asked(&host, id), Some(Asking::Discard)));
    crate::asking::stop_asking(&mut host, id);
    assert!(follow_drafts(&mut host));
    assert!(matches!(asked(&host, id), Some(Asking::Left)));
}
