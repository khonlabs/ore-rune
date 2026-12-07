use ore_core::ServerError;
use ore_core::outbox::Failure;

use super::SendError;

fn turned_back(error: ServerError) -> Failure {
    SendError::TurnedBack(error).failure()
}

#[test]
fn a_message_turned_back_for_a_reason_that_passes_is_tried_again_later() {
    let why = "No connection.".to_owned();
    assert_eq!(turned_back(ServerError::Unavailable(why.clone())), Failure::Later(why));
    let why = "Slow down.".to_owned();
    assert_eq!(turned_back(ServerError::RateLimited(why.clone())), Failure::Later(why));
    let why = "Wrong password.".to_owned();
    assert_eq!(turned_back(ServerError::SignInRefused(why.clone())), Failure::Later(why));
    assert_eq!(turned_back(ServerError::NoCredentials), Failure::Later(ServerError::NoCredentials.to_string()));
}

#[test]
fn a_message_the_server_wont_take_waits_for_the_person() {
    let why = "Recipient unknown.".to_owned();
    assert_eq!(turned_back(ServerError::Refused(why.clone())), Failure::Refused(why));
    let why = "The server said something odd.".to_owned();
    assert_eq!(turned_back(ServerError::Garbled(why.clone())), Failure::Refused(why));
}

#[test]
fn a_message_that_may_have_gone_is_never_sent_again_on_its_own() {
    let why = "The connection dropped.".to_owned();
    assert_eq!(SendError::Uncertain(why.clone()).failure(), Failure::Uncertain(why));
}

#[test]
fn only_credentials_turned_down_or_missing_want_the_person_to_sign_in() {
    assert!(SendError::TurnedBack(ServerError::SignInRefused("Wrong password.".to_owned())).wants_sign_in());
    assert!(SendError::TurnedBack(ServerError::NoCredentials).wants_sign_in());
    assert!(!SendError::TurnedBack(ServerError::Unavailable("No connection.".to_owned())).wants_sign_in());
    assert!(!SendError::Uncertain("The connection dropped.".to_owned()).wants_sign_in());
}
