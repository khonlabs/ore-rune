use std::time::Duration;

use crate::Error;
use crate::response::{Condition, Data};
use crate::testing::{LATER, QUIET, client, sent};

const RENEW: Duration = Duration::from_secs(10 * 60);

#[test]
fn what_the_server_says_while_ore_waits_ends_the_wait() {
    let mut client = client("IDLE", &format!("+ idling\r\n{LATER}* 4 EXISTS\r\na1 OK IDLE terminated\r\n"));
    assert_eq!(client.idle(RENEW), Ok(vec![Data::Exists(4)]));
    assert_eq!(sent(&client), "a1 IDLE\r\nDONE\r\n");
    assert_eq!(client.connection().waits(), [Some(RENEW), None], "each read waits as long as before after");
}

#[test]
fn a_server_that_keeps_quiet_ends_the_wait_once_it_is_to_be_renewed() {
    let mut quiet = client("IDLE", &format!("+ idling\r\n{QUIET}a1 OK IDLE terminated\r\n"));
    assert_eq!(quiet.idle(RENEW), Ok(vec![]));
    assert_eq!(sent(&quiet), "a1 IDLE\r\nDONE\r\n");
    assert_eq!(quiet.connection().waits(), [Some(RENEW), None]);

    // Nothing of what came next was lost to the wait.
    let mut later = client("IDLE", &format!("+ idling\r\n{QUIET}* 1 EXPUNGE\r\na1 OK IDLE terminated\r\n"));
    assert_eq!(later.idle(RENEW), Ok(vec![Data::Expunge(1)]), "said as the wait ended, it comes with its end");
}

#[test]
fn a_wait_goes_on_a_stretch_at_a_time_until_the_server_speaks_or_it_is_to_end() {
    let stretch = Duration::from_secs(1);
    let mut quiet = client("IDLE", &format!("+ idling\r\n{QUIET}{QUIET}a1 OK IDLE terminated\r\n"));
    let mut left = 2;
    let heard = quiet.idle_while(|| {
        left -= 1;
        (left >= 0).then_some(stretch)
    });
    assert_eq!(heard, Ok(vec![]));
    assert_eq!(sent(&quiet), "a1 IDLE\r\nDONE\r\n", "one wait, however many stretches");
    assert_eq!(quiet.connection().waits(), [Some(stretch), None, Some(stretch), None]);

    let mut spoken = client("IDLE", &format!("+ idling\r\n{QUIET}* 4 EXISTS\r\na1 OK IDLE terminated\r\n"));
    assert_eq!(spoken.idle_while(|| Some(stretch)), Ok(vec![Data::Exists(4)]));
}

#[test]
fn what_came_before_the_server_was_ready_to_wait_ends_the_wait_at_once() {
    let mut client = client("IDLE", "* 2 EXPUNGE\r\n+ idling\r\na1 OK IDLE terminated\r\n");
    assert_eq!(client.idle(RENEW), Ok(vec![Data::Expunge(2)]));
    assert_eq!(sent(&client), "a1 IDLE\r\nDONE\r\n");
    assert_eq!(client.connection().waits(), [], "never waited");
}

#[test]
fn a_server_that_ends_the_wait_itself_is_told_nothing_more() {
    let mut client = client("IDLE", &format!("+ idling\r\n{LATER}a1 OK IDLE timed out\r\n"));
    assert_eq!(client.idle(RENEW), Ok(vec![]));
    assert_eq!(sent(&client), "a1 IDLE\r\n");
}

#[test]
fn a_server_that_doesnt_wait_so_is_asked_nothing() {
    let mut client = client("", "");
    assert!(matches!(client.idle(RENEW), Err(Error::Unsupported(_))));
    assert_eq!(sent(&client), "");
}

#[test]
fn a_server_that_wont_wait_now_says_why() {
    let mut client = client("IDLE", "a1 NO [UNAVAILABLE] Try later\r\n");
    let Err(Error::Refused(state)) = client.idle(RENEW) else { panic!("refused") };
    assert_eq!((state.condition, state.text.as_str()), (Condition::No, "Try later"));
}

#[test]
fn a_server_that_lets_go_while_ore_waits_says_why_it_closed() {
    let mut farewell = client("IDLE", &format!("+ idling\r\n{LATER}* BYE Autologout; idle for too long\r\n"));
    let Err(Error::LetGo(state)) = farewell.idle(RENEW) else { panic!("let go") };
    assert_eq!((state.condition, state.text.as_str()), (Condition::Bye, "Autologout; idle for too long"));
    assert_eq!(sent(&farewell), "a1 IDLE\r\n", "nothing more is said to a server that let go");

    let mut dropped = client("IDLE", "+ idling\r\n");
    assert!(matches!(dropped.idle(RENEW), Err(Error::Closed(_))), "the connection ended without a word");
}

#[test]
fn what_the_server_offers_while_ore_waits_is_learned() {
    let mut client =
        client("IDLE", &format!("+ idling\r\n{LATER}* CAPABILITY IMAP4rev1 IDLE MOVE\r\na1 OK IDLE terminated\r\n"));
    client.idle(RENEW).unwrap();
    assert!(client.offers("MOVE"));
}
