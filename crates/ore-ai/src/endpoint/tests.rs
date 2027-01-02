use super::*;

#[test]
fn an_https_address_is_kept_without_its_trailing_slashes() {
    let endpoint = Endpoint::parse("  https://openrouter.ai/api/v1//  ").unwrap();
    assert_eq!(endpoint.as_str(), "https://openrouter.ai/api/v1");
    assert_eq!(endpoint.join("models"), "https://openrouter.ai/api/v1/models");
    assert_eq!(endpoint.join("/chat/completions"), "https://openrouter.ai/api/v1/chat/completions");
}

#[test]
fn the_scheme_is_read_whatever_its_case() {
    assert!(Endpoint::parse("HTTPS://api.groq.com/openai/v1").is_ok());
    assert!(Endpoint::parse("Http://localhost:11434/v1").is_ok());
}

#[test]
fn plain_http_is_taken_only_to_this_computer() {
    for local in
        ["http://localhost:11434/v1", "http://127.0.0.1:1234/v1", "http://127.5.6.7/v1", "http://[::1]:8080/v1"]
    {
        assert!(Endpoint::parse(local).is_ok(), "{local}");
    }
    for remote in
        ["http://192.168.1.20:11434/v1", "http://example.com/v1", "http://localhost.example.com/v1", "http://[::2]/v1"]
    {
        assert_eq!(Endpoint::parse(remote), Err(EndpointProblem::NotSecure), "{remote}");
    }
}

#[test]
fn nothing_written_is_empty() {
    assert_eq!(Endpoint::parse("   "), Err(EndpointProblem::Empty));
    assert_eq!(Endpoint::parse("/"), Err(EndpointProblem::Empty));
}

#[test]
fn what_is_no_web_address_is_refused() {
    for written in [
        "api.openai.com/v1",
        "ftp://example.com",
        "https://",
        "https:///v1",
        "https://user:pass@example.com/v1",
        "https://example.com/v1?key=secret",
        "https://example.com/v1#part",
        "https://exa mple.com/v1",
    ] {
        assert_eq!(Endpoint::parse(written), Err(EndpointProblem::NotAnAddress), "{written}");
    }
}

#[test]
fn a_server_is_its_scheme_host_and_port_whatever_the_path_and_the_case() {
    let server = |written: &str| Endpoint::parse(written).unwrap().server();
    assert_eq!(server("https://openrouter.ai/api/v1"), "https://openrouter.ai");
    assert_eq!(server("HTTPS://OpenRouter.ai"), "https://openrouter.ai");
    assert_eq!(server("http://localhost:11434/v1"), "http://localhost:11434");
    assert_ne!(server("http://localhost:1234/v1"), server("http://localhost:11434/v1"), "another port, another server");
    assert_ne!(server("https://localhost/v1"), server("http://localhost/v1"));
    assert_ne!(server("https://api.example.com.evil.example/v1"), server("https://api.example.com/v1"));
}

#[test]
fn a_port_is_no_part_of_the_host() {
    assert_eq!(host("localhost:11434"), Some("localhost"));
    assert_eq!(host("[::1]:8080"), Some("::1"));
    assert_eq!(host("example.com"), Some("example.com"));
    assert_eq!(host(":8080"), None);
}

#[test]
fn each_problem_says_what_to_write() {
    for problem in [EndpointProblem::Empty, EndpointProblem::NotAnAddress, EndpointProblem::NotSecure] {
        assert!(problem.to_string().ends_with('.'));
    }
}
