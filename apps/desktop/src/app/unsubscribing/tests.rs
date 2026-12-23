use std::sync::{Arc, Mutex};

use ore_core::{Body, MessageId, Unsubscribe};
use ore_net::{FetchError, Http, Request, Response};
use rune::Runtime;

use super::Unsubscribing;
use crate::App;
use crate::testing::{click, demo, rows, settle, told, window};

/// A list's server answering each post with `status`, keeping each it was sent.
struct List {
    status: u16,
    posts: Mutex<Vec<Request>>,
}

impl Http for List {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        self.posts.lock().unwrap().push(request.clone());
        Ok(Response { status: self.status, content_type: None, retry_after: None, body: Vec::new() })
    }
}

/// The demo in a window, leaving lists through `list`, its newest message from a list that
/// leaves `way`, open.
fn reading(list: Arc<List>, way: Unsubscribe) -> (Runtime<App>, std::sync::mpsc::Receiver<()>, MessageId) {
    let mut app = demo();
    app.unsubscribing = Unsubscribing::new(list, app.wake.clone());
    let (mut rt, woken) = window(app);
    let newest = rows(&rt.state)[0];
    let body = Body { unsubscribe: Some(way), ..Body::text("News of the week.") };
    rt.state.store.set_body(newest, body).unwrap();
    click(&mut rt, &woken, &format!("message-{}", newest.0));
    (rt, woken, newest)
}

fn unsubscribe(rt: &mut Runtime<App>, woken: &std::sync::mpsc::Receiver<()>, message: MessageId) {
    click(rt, woken, &format!("reader-message-{}-unsubscribe", message.0));
    click(rt, woken, "reader-unsubscribe-confirm");
}

fn sender(rt: &Runtime<App>, message: MessageId) -> String {
    rt.state.store.message(message).unwrap().from.display_name().to_owned()
}

fn said(rt: &Runtime<App>) -> Vec<String> {
    told(rt).into_iter().map(|(_, said)| said).collect()
}

#[test]
fn one_click_posts_to_the_list_and_says_it_left() {
    let list = Arc::new(List { status: 200, posts: Mutex::new(Vec::new()) });
    let (mut rt, woken, open) = reading(list.clone(), Unsubscribe::OneClick("https://list.example/u/7".into()));
    unsubscribe(&mut rt, &woken, open);
    settle(&mut rt, &woken);

    let posts = list.posts.lock().unwrap().clone();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].url, "https://list.example/u/7");
    assert_eq!(posts[0].body, b"List-Unsubscribe=One-Click");
    assert!(
        posts[0]
            .headers
            .iter()
            .any(|(name, value)| *name == "Content-Type" && value == "application/x-www-form-urlencoded")
    );
    assert_eq!(said(&rt), [format!("Unsubscribed from {}", sender(&rt, open))]);
}

#[test]
fn a_list_that_refuses_is_told() {
    let list = Arc::new(List { status: 500, posts: Mutex::new(Vec::new()) });
    let (mut rt, woken, open) = reading(list, Unsubscribe::OneClick("https://list.example/u/7".into()));
    unsubscribe(&mut rt, &woken, open);
    settle(&mut rt, &woken);
    let why = format!("Couldn’t unsubscribe from {}: its list answered 500.", sender(&rt, open));
    assert_eq!(said(&rt), [why]);
}

#[test]
fn a_message_goes_to_the_lists_one_address_from_the_account_it_wrote_to() {
    let list = Arc::new(List { status: 200, posts: Mutex::new(Vec::new()) });
    let link = "mailto:leave@list.example?cc=someone@else.example&subject=Stop";
    let (mut rt, woken, open) = reading(list.clone(), Unsubscribe::Mail(link.into()));
    unsubscribe(&mut rt, &woken, open);

    assert!(list.posts.lock().unwrap().is_empty());
    let queued: Vec<_> = rt.state.store.outbox().map(|queued| queued.draft.clone()).collect();
    assert_eq!(queued.len(), 1);
    let draft = &queued[0];
    assert_eq!((draft.to.as_str(), draft.cc.as_str(), draft.subject.as_str()), ("leave@list.example", "", "Stop"));
    assert_eq!(draft.account, rt.state.store.message(open).unwrap().account);
    // The demo's accounts reach no server, so it waits in the Outbox there.
    assert_eq!(said(&rt)[0], format!("Unsubscribed from {}", sender(&rt, open)));
}
