use ore_core::ServerError;
use ore_imap::{Code, Condition, Error, State};

use super::{Kind, failure, sign_in_failure};

fn state(condition: Condition, code: Option<Code>, text: &str) -> State {
    State { condition, code, text: text.to_owned() }
}

fn no(code: Option<Code>, text: &str) -> Error {
    Error::Refused(state(Condition::No, code, text))
}

fn bye(code: Option<Code>, text: &str) -> Error {
    Error::LetGo(state(Condition::Bye, code, text))
}

/// Has `said` come to `kind`, saying what the server said.
fn comes_to(said: ServerError, kind: Kind, error: &Error) {
    assert_eq!(said, kind(error.to_string()));
}

#[test]
fn a_server_that_can_t_serve_ore_for_now_doesnt_turn_the_password_down() {
    for error in [
        no(Some(Code::Alert), "Too many simultaneous connections. (Failure)"),
        no(None, "System Error (Failure)"),
        no(Some(Code::Unavailable), "Temporary authentication failure."),
        no(Some(Code::ServerBug), "Internal error occurred."),
        no(None, "Maximum number of simultaneous connections exceeded"),
        no(None, "Temporary authentication failure"),
        no(None, "Server is busy, try again later"),
        no(None, "Service temporarily unavailable"),
        no(None, "Too many logins"),
        bye(None, "Temporary System Error"),
    ] {
        comes_to(sign_in_failure(error.clone()), ServerError::Unavailable, &error);
    }
}

#[test]
fn a_server_that_asks_ore_to_slow_down_is_heard_wherever_it_says_so() {
    let limits = "Account exceeded command or bandwidth limits. (Failure)";
    for error in [
        no(Some(Code::Alert), limits),
        no(Some(Code::OverQuota), limits),
        no(Some(Code::Throttled), "Slow down"),
        no(Some(Code::Limit), "LOGIN Rate limit hit"),
        bye(Some(Code::OverQuota), "Account exceeded command or bandwidth limits."),
        Error::Rejected(state(
            Condition::Bad,
            None,
            "Request is throttled. Suggested Backoff Time: 299961 milliseconds",
        )),
    ] {
        comes_to(failure(error.clone()), ServerError::RateLimited, &error);
        comes_to(sign_in_failure(error.clone()), ServerError::RateLimited, &error);
    }
}

#[test]
fn any_other_no_turns_down_who_signs_in() {
    for error in [
        no(Some(Code::SignInRefused), "Invalid credentials (Failure)"),
        no(Some(Code::SignInRefused), "Authentication failed, too many tries"),
        no(None, "LOGIN failed. Please try again."),
        no(Some(Code::Alert), "Application-specific password required (Failure)"),
        no(Some(Code::Other("WEBALERT".to_owned())), "Web login required. (Failure)"),
        no(None, "LOGIN failed"),
    ] {
        comes_to(sign_in_failure(error.clone()), ServerError::SignInRefused, &error);
    }
}

#[test]
fn a_no_to_anything_else_is_for_good_unless_it_says_that_it_passes() {
    for error in [
        no(Some(Code::OverQuota), "Not enough disk quota"),
        no(Some(Code::ServerBug), "Something went wrong with that mailbox"),
        no(Some(Code::NonExistent), "No such mailbox"),
        no(None, "Can't move there"),
        no(None, "Too many keywords in the mailbox"),
        // A limit of what it keeps (RFC 5530), which asking again never gets past.
        no(Some(Code::Limit), "At most 32 flags in one mailbox supported"),
        Error::Rejected(state(Condition::Bad, None, "Could not parse command")),
    ] {
        comes_to(failure(error.clone()), ServerError::Refused, &error);
    }
    for busy in [
        no(None, "System Error (Failure)"),
        no(None, "UID FETCH Temporary failure on server"),
        no(None, "UID FETCH Service is temporarily not available"),
        Error::Rejected(state(Condition::Bad, None, "User is authenticated but not connected.")),
    ] {
        comes_to(failure(busy.clone()), ServerError::Unavailable, &busy);
    }
    let signed_out = no(Some(Code::SignInRefused), "Session expired");
    comes_to(failure(signed_out.clone()), ServerError::SignInRefused, &signed_out);
}

#[test]
fn a_server_that_reads_ascii_alone_is_said_to_in_words_a_person_knows() {
    let refused = failure(no(Some(Code::BadCharset), "The specified charset is not supported."));
    let ServerError::Refused(why) = refused else { panic!("{refused:?}") };
    assert_eq!(why, "This server can only look for words in plain Latin letters.");
}

#[test]
fn a_goodbye_is_a_server_gone_for_now() {
    let error = bye(None, "Autologout; idle for too long");
    comes_to(failure(error.clone()), ServerError::Unavailable, &error);
}
