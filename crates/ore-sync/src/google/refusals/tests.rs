use super::*;

fn throttled(message: &str) -> Vec<u8> {
    let reason = serde_json::json!({ "domain": "usageLimits", "reason": "rateLimitExceeded", "message": message });
    serde_json::json!({ "error": { "code": 429, "message": message, "errors": [reason] } }).to_string().into_bytes()
}

#[test]
fn a_limit_says_until_when_where_google_does() {
    let until = |message: &str| match limit(429, &throttled(message)) {
        Some(Limit::Requests { until }) => until,
        other => panic!("{message}: {other:?}"),
    };
    let half_past = "2026-12-24T09:30:00.123Z".parse().unwrap();
    assert_eq!(until("User-rate limit exceeded.  Retry after 2026-12-24T09:30:00.123Z"), Some(half_past));
    assert_eq!(until("User-rate limit exceeded. Retry after 2026-12-24T09:30:00.123Z."), Some(half_past));
    assert_eq!(until("Too many concurrent requests for user"), None);
    assert_eq!(until("Retry after a while"), None);
    assert_eq!(limit(429, b""), Some(Limit::Requests { until: None }), "whatever it says");
}

#[test]
fn too_much_mail_sent_is_no_limit_on_anything_else() {
    for message in [
        "User-rate limit exceeded (Mail sending)",
        "User-rate limit exceeded.  Retry after 2026-12-25T09:30:00.123Z (Mail sending)",
    ] {
        assert_eq!(limit(429, &throttled(message)), Some(Limit::Sending), "{message}");
    }
}

#[test]
fn a_request_not_allowed_met_no_limit() {
    assert_eq!(limit(403, &throttled("Rate Limit Exceeded")), Some(Limit::Requests { until: None }));
    let denied = br#"{"error":{"code":403,"message":"Forbidden","errors":[{"reason":"forbidden"}]}}"#;
    assert_eq!(limit(403, denied), None);
    assert_eq!(limit(403, b"<html>"), None);
    assert_eq!(limit(400, &throttled("Rate Limit Exceeded")), None);
}
