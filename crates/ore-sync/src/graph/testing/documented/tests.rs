use std::panic::{AssertUnwindSafe, catch_unwind};

use ore_net::{Method, Request};
use serde_json::json;

use super::{REQUESTS, hold};
use crate::graph::SCOPES;
use crate::graph::api::{IMMUTABLE_IDS, ROOT};

fn asking(method: Method, at: &str) -> Request {
    Request::new(method, format!("{ROOT}{at}")).header("Prefer", IMMUTABLE_IDS)
}

fn is_documented(request: &Request) -> bool {
    catch_unwind(AssertUnwindSafe(|| hold(request))).is_ok()
}

#[test]
fn ore_asks_for_no_permission_that_nothing_it_does_needs() {
    // Those of signing in are asked for no request: who signed in, and staying so.
    let needed = |scope: &str| {
        ["openid", "offline_access"].contains(&scope)
            || REQUESTS.iter().any(|known| {
                let others = SCOPES.iter().filter(|other| **other != scope);
                !others.into_iter().any(|other| known.allowed_by.contains(other))
            })
    };
    assert!(SCOPES.iter().all(|scope| needed(scope)));
}

#[test]
fn a_request_no_page_describes_is_told_from_one_that_is_described() {
    for at in [
        "/me/messages/m1?%24select=parentFolderId,isRead",
        "/me/messages?%24filter=receivedDateTime%20ge%202026-01-01T00%3A00%3A00Z&%24orderby=receivedDateTime%20desc",
        "/me/messages/m1?%24expand=singleValueExtendedProperties(%24filter%3Did%20eq%20'Integer%200x0E07')",
        "/me/mailFolders/inbox/messages/delta?%24select=subject",
    ] {
        assert!(is_documented(&asking(Method::Get, at)), "{at}");
    }
    for at in [
        "/me/messages/m1?%24select=folderId",
        "/me/messages?%24filter=received%20ge%202026-01-01T00%3A00%3A00Z",
        "/me/messages?%24orderby=received%20desc",
        "/me/messages?%24top=5000",
        "/me/messages/m1?%24expand=singleValueExtendedProperties(%24filter%3Did%20eq%20'0x0E07')",
        "/me/messages/m1?%24expand=properties",
        "/me/messages/m1?%24top=5",
        "/me/mailFolders/inbox/messages/delta?%24search=%22lunch%22",
        "/me/mailFolders/inbox/subfolders",
        "/me/calendars",
    ] {
        assert!(!is_documented(&asking(Method::Get, at)), "{at}");
    }
    let nameless = Request::get(format!("{ROOT}/me/messages/m1"));
    assert!(!is_documented(&nameless), "it asks for names that change with every move");
}

#[test]
fn what_a_request_says_is_what_its_page_takes_in_a_batch_too() {
    let patch = |body: serde_json::Value| {
        let alone = asking(Method::Patch, "/me/messages/m1").body("application/json", body.to_string());
        let headers = json!({ "Prefer": IMMUTABLE_IDS, "Content-Type": "application/json" });
        let item = json!({ "id": "0", "method": "PATCH", "url": "/me/messages/m1", "headers": headers, "body": body });
        let batch = json!({ "requests": [item] }).to_string();
        let batched = Request::post(format!("{ROOT}/$batch")).body("application/json", batch);
        [is_documented(&alone), is_documented(&batched)]
    };
    assert_eq!(patch(json!({ "isRead": true, "flag": { "flagStatus": "flagged" } })), [true, true]);
    assert_eq!(patch(json!({ "read": true })), [false, false]);
    assert_eq!(patch(json!({ "flag": { "status": "flagged" } })), [false, false]);
}
