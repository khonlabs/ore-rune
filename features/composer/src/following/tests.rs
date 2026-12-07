use ore_core::{
    Account, AccountEdit, AccountId, Answer, Draft, Mailbox, MailboxId, MailboxRole, Prefill, Provider, SenderAlias,
    fixture,
};

use super::*;
use crate::leaving::close;
use crate::start::Request;
use crate::tests::{Host, message};
use crate::{leave_all, open};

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
    host.dock.composer(id)?.asking.as_ref()
}

/// The alert composer `id` shows: its title and message.
fn said(host: &Host, id: ComposerId) -> (&str, &str) {
    match asked(host, id) {
        Some(Asking::Alert { title, message, .. }) => (title, message),
        other => panic!("no alert but {other:?}"),
    }
}

/// Adds account `id`, with a Drafts when `drafts`: an account just added has none until its
/// server's mailboxes are listed.
fn added(host: &mut Host, id: u64, drafts: bool) -> AccountId {
    let id = AccountId(id);
    let drafts = drafts.then(|| Mailbox::new(MailboxId(id.0 * 10), id, MailboxRole::Drafts, "Drafts"));
    let account = Account::new(id, Provider::Gmail, format!("ploy{}@ore.example", id.0), "Ploy");
    host.store.add_account(account, drafts.into_iter().collect()).unwrap();
    id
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
