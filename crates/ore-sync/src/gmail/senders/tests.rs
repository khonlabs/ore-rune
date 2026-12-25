use ore_core::{SenderAlias, ServerError};
use ore_net::{FetchError, Method};
use serde_json::json;

use super::listed;
use crate::gmail::testing::{self, Gmail, note};
use crate::job::{Done, Job, run};
use crate::SendError;
use crate::transport::testing::send_in_steps;

/// The account's own address, with a Reply-To, an alias of the person's with its own name and Reply-To,
/// which new mail goes from, another
/// mailbox they send as, one Gmail waits to have verified, and one an administrator gave, which
/// says nothing of being verified.
fn send_as() -> serde_json::Value {
    json!([
        {
            "sendAsEmail": "me@gmail.com", "displayName": "Me at Gmail", "replyToAddress": "me@work.example",
            "isPrimary": true, "treatAsAlias": false
        },
        {
            "sendAsEmail": "nok@work.example", "displayName": " Nok Chaiyo ", "replyToAddress": "nok@gmail.com",
            "isDefault": true, "treatAsAlias": true, "verificationStatus": "accepted"
        },
        {
            "sendAsEmail": "help@work.example", "displayName": "Help Desk", "treatAsAlias": false,
            "verificationStatus": "accepted"
        },
        { "sendAsEmail": "late@work.example", "verificationStatus": "pending" },
        { "sendAsEmail": "staff@work.example" }
    ])
}

fn uploads(gmail: &Gmail) -> usize {
    gmail.asked().iter().filter(|request| request.method == Method::Post && request.url.contains("/upload/")).count()
}

fn lists(gmail: &Gmail) -> usize {
    gmail.asked().iter().filter(|request| request.url.ends_with("/settings/sendAs")).count()
}

#[test]
fn the_account_sends_from_the_addresses_gmail_sends_as_but_those_pending_the_default_first() {
    let gmail = Gmail::new();
    gmail.send_as(send_as());

    let listed = listed(&testing::account(&gmail).api).unwrap();

    let nok = SenderAlias {
        name: "Nok Chaiyo".into(),
        reply_to: "nok@gmail.com".into(),
        ..SenderAlias::new("nok@work.example")
    };
    let own = SenderAlias { reply_to: "me@work.example".into(), ..SenderAlias::new("me@gmail.com") };
    let help = SenderAlias { name: "Help Desk".into(), is_own: false, ..SenderAlias::new("help@work.example") };
    assert_eq!(listed, [nok, own, help, SenderAlias::new("staff@work.example")]);
}

#[test]
fn the_senders_come_with_the_mailboxes_and_a_list_that_isnt_the_accounts_leaves_them_as_they_are() {
    let gmail = Gmail::new();
    gmail.send_as(send_as());
    let account = testing::account(&gmail);

    let Done::Listed(Ok(listing)) = run(&mut account.session(), Job::List) else { panic!("listed") };
    assert_eq!(listing.senders.map(|senders| senders.len()), Some(4));

    gmail.send_as(json!([{ "sendAsEmail": "staff@work.example" }]));
    let Done::Listed(Ok(listing)) = run(&mut account.session(), Job::List) else { panic!("listed") };
    assert_eq!(listing.senders, None, "a list without the account's own address isn't its list");
    assert!(!listing.mailboxes.is_empty());
}

#[test]
fn mail_from_the_accounts_own_address_goes_without_asking_which_addresses_it_sends_from() {
    let gmail = Gmail::new();
    gmail.send_as(json!([]));
    let mut transport = testing::account(&gmail).transport();

    send_in_steps(&mut transport, &note(" Me@Gmail.com")).unwrap();

    assert_eq!((lists(&gmail), uploads(&gmail)), (0, 1));
}

#[test]
fn mail_goes_only_from_an_address_gmail_sends_it_from() {
    let gmail = Gmail::new();
    gmail.send_as(send_as());
    let mut transport = testing::account(&gmail).transport();

    for from in ["NOK@work.example", "staff@work.example"] {
        send_in_steps(&mut transport, &note(from)).unwrap();
    }
    assert_eq!((lists(&gmail), uploads(&gmail)), (2, 2), "asked each time: the list changes in Gmail's settings");

    let pending = send_in_steps(&mut transport, &note("late@work.example"));
    let unverified =
        matches!(&pending, Err(SendError::TurnedBack(ServerError::Refused(why))) if why.contains("verified"));
    assert!(unverified, "{pending:?}");
    let gone = send_in_steps(&mut transport, &note("old@work.example"));
    let refused = ServerError::Refused("This Gmail account no longer sends from old@work.example.".to_owned());
    assert_eq!(gone, Err(SendError::TurnedBack(refused)));
    assert_eq!(uploads(&gmail), 2, "turned back before anything went");
}

#[test]
fn a_list_gmail_wont_give_turns_mail_back_only_while_gmail_cant_be_asked() {
    let gmail = Gmail::new();
    let mut transport = testing::account(&gmail).transport();

    gmail.cut_off(FetchError::Unreachable("no route to host".to_owned()));
    let out_of_reach = send_in_steps(&mut transport, &note("staff@work.example"));
    assert!(matches!(out_of_reach, Err(SendError::TurnedBack(ServerError::Unavailable(_)))), "{out_of_reach:?}");
    assert_eq!(uploads(&gmail), 0);
    gmail.heal();
    gmail.send_as(json!([]));
    send_in_steps(&mut transport, &note("staff@work.example")).unwrap();
    assert_eq!(uploads(&gmail), 1, "a list that says nothing refuses nothing");
}
