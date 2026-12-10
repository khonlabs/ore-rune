use super::*;

#[test]
fn a_request_carries_what_it_was_given() {
    let request = Request::post("https://example.com/token")
        .header("Authorization", "Bearer abc")
        .body("application/x-www-form-urlencoded", "a=1");
    assert_eq!(request.method, Method::Post);
    assert_eq!(
        request.headers,
        [("Authorization", "Bearer abc".to_owned()), ("Content-Type", "application/x-www-form-urlencoded".to_owned())]
    );
    assert_eq!(request.body, b"a=1");
}

#[test]
fn only_secure_services_are_asked() {
    // Turned away before any connection: `.invalid` names no server at all.
    assert_eq!(Web::new().send(&Request::get("http://api.invalid/")), Err(FetchError::NotSecure));
}

#[test]
fn plain_http_goes_only_to_this_computer() {
    for local in
        ["http://localhost:11434/v1/models", "http://LOCALHOST/x", "http://127.0.0.1:1234/v1", "http://[::1]:8080/"]
    {
        assert_eq!(route(local), Ok(Route::Local), "{local}");
    }
    for remote in ["http://192.168.1.2/v1", "http://localhost.example.com/", "http://example.com/", "http://[::2]/"] {
        assert_eq!(route(remote), Err(FetchError::NotSecure), "{remote}");
    }
    assert_eq!(route("https://api.openai.com/v1/models"), Ok(Route::Secure));
    assert_eq!(route("HTTPS://localhost/"), Ok(Route::Secure));
}

#[test]
fn a_success_is_any_two_hundred() {
    assert!(Response { status: 204, content_type: None, body: Vec::new() }.is_success());
    assert!(!Response { status: 401, content_type: None, body: Vec::new() }.is_success());
}
