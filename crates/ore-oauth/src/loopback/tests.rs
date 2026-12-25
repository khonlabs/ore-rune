use std::thread;

use ore_core::Secret;

use super::*;
use crate::testing::client;
use crate::{Pkce, Purpose};

/// A sign-in whose page was given the state `s`, waiting for the browser: the address it comes
/// back to, and what the wait comes to.
fn waiting() -> (String, thread::JoinHandle<Result<String, SignInError>>) {
    let loopback = Loopback::open().unwrap();
    let redirect = loopback.redirect();
    let pkce = Pkce::from_verifier(Secret::new("v"));
    let authorization = Authorization::with(&client(), &redirect, Purpose::Add, "s".to_owned(), pkce);
    (redirect, thread::spawn(move || loopback.wait(&authorization)))
}

/// What a browser at `address` is shown for `target`.
fn browse(address: &str, target: &str) -> String {
    let mut stream = TcpStream::connect(address.trim_start_matches("http://")).unwrap();
    write!(stream, "GET {target} HTTP/1.1\r\nHost: {address}\r\nAccept: text/html\r\n\r\n").unwrap();
    let mut page = String::new();
    stream.read_to_string(&mut page).unwrap();
    page
}

#[test]
fn the_browser_comes_back_on_this_computer_with_the_answer() {
    let (redirect, waiting) = waiting();
    assert!(redirect.starts_with("http://127.0.0.1:"), "{redirect}");

    // A connection opened ahead and left silent, and an icon asked for, don't end the wait.
    let silent = TcpStream::connect(redirect.trim_start_matches("http://")).unwrap();
    assert!(browse(&redirect, "/favicon.ico").starts_with("HTTP/1.1 404"));
    let page = browse(&redirect, "/?state=s&code=4%2F0Ab");
    drop(silent);

    assert!(page.starts_with("HTTP/1.1 200 OK"), "{page}");
    assert!(page.contains("Go back to Ore"));
    assert!(!page.contains("4/0Ab"), "the code isn't shown back");
    assert_eq!(waiting.join().unwrap(), Ok("4/0Ab".to_owned()));
}

#[test]
fn what_answers_another_sign_in_is_told_so_and_ends_nothing() {
    let (redirect, waiting) = waiting();
    for another in ["/?state=earlier&code=theirs", "/?code=theirs", "/?state=earlier&error=access_denied", "/?"] {
        let page = browse(&redirect, another);
        assert!(page.starts_with("HTTP/1.1 400") && page.contains("isn’t the sign-in Ore is waiting for"), "{page}");
    }
    browse(&redirect, "/?state=s&code=4%2F0Ab");
    assert_eq!(waiting.join().unwrap(), Ok("4/0Ab".to_owned()));
}

#[test]
fn a_person_who_declines_is_told_ore_wasnt_signed_in() {
    let (redirect, waiting) = waiting();
    assert!(browse(&redirect, "/?error=access_denied&state=s").contains("Ore wasn’t signed in"));
    assert_eq!(waiting.join().unwrap(), Err(SignInError::Declined));
}

#[test]
fn a_request_whose_head_comes_in_pieces_is_answered_once_read_whole() {
    let (redirect, waiting) = waiting();
    let mut stream = TcpStream::connect(redirect.trim_start_matches("http://")).unwrap();

    stream.write_all(b"GET /?state=s&code=c HTTP/1.1\r\n").unwrap();
    thread::sleep(Duration::from_millis(50));
    // Cookies other apps on this computer set for its address come too.
    let cookies = "x".repeat(20_000);
    write!(stream, "Host: {redirect}\r\nCookie: session={cookies}\r\n\r\n").unwrap();
    let mut page = String::new();
    stream.read_to_string(&mut page).unwrap();

    assert!(page.contains("Go back to Ore"), "{page}");
    assert_eq!(waiting.join().unwrap(), Ok("c".to_owned()));
}

#[test]
fn a_wait_stopped_from_elsewhere_ends_without_an_answer() {
    let loopback = Loopback::open().unwrap();
    let stopper = loopback.stopper();
    let authorization = Authorization::new(&client(), &loopback.redirect(), Purpose::Add);
    let waiting = thread::spawn(move || loopback.wait(&authorization));
    stopper.stop();
    assert_eq!(waiting.join().unwrap(), Err(SignInError::Stopped));
    stopper.stop();
}

#[test]
fn only_a_get_names_what_it_asks_for() {
    assert_eq!(target("GET /?code=1 HTTP/1.1").as_deref(), Some("/?code=1"));
    assert_eq!(target("POST / HTTP/1.1"), None);
    assert_eq!(target("GET"), None);
}
