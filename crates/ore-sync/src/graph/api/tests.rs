use ore_core::ServerError;
use ore_net::Response;

use super::found;

fn answer(status: u16, code: &str) -> Result<Option<Vec<u8>>, ServerError> {
    let body = format!(r#"{{"error":{{"code":"{code}","message":"detail"}}}}"#);
    found(Response { status, content_type: None, body: body.into_bytes() })
}

#[test]
fn what_graph_has_nothing_of_or_no_longer_knows_the_round_of_is_nothing() {
    assert_eq!(found(Response { status: 200, content_type: None, body: b"{}".to_vec() }), Ok(Some(b"{}".to_vec())));
    assert_eq!(answer(404, "ErrorItemNotFound"), Ok(None));
    assert_eq!(answer(410, "Gone"), Ok(None));
    assert_eq!(answer(400, "SyncStateNotFound"), Ok(None));
    assert_eq!(answer(400, "syncStateInvalid"), Ok(None));
}

#[test]
fn graphs_refusals_mean_for_the_account_what_they_say() {
    assert!(matches!(answer(401, "InvalidAuthenticationToken"), Err(ServerError::SignInRefused(_))));
    assert!(matches!(answer(403, "ErrorAccessDenied"), Err(ServerError::SignInRefused(_))));
    assert_eq!(answer(403, "ErrorSendAsDenied"), Err(ServerError::Refused("detail".to_owned())));
    assert!(matches!(answer(429, "ApplicationThrottled"), Err(ServerError::RateLimited(_))));
    assert_eq!(answer(503, "ServiceUnavailable"), Err(ServerError::Unavailable("detail".to_owned())));
    assert_eq!(answer(400, "ErrorInvalidRequest"), Err(ServerError::Refused("detail".to_owned())));
}

#[test]
fn an_account_graph_keeps_no_mailbox_of_is_no_missing_message() {
    let missing = answer(404, "MailboxNotEnabledForRESTAPI");
    assert!(matches!(&missing, Err(ServerError::Refused(why)) if why.contains("no Outlook mailbox")), "{missing:?}");
}
