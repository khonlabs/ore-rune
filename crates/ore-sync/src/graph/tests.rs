use std::sync::Mutex;

use ore_core::{MailboxRole, RemoteMailboxId, RemoteRef, Secret, ServerError, SyncScope, SyncState};
use ore_net::{FetchError, Http, Request, Response};
use ore_oauth::Identity;

use super::testing::{Graph, account, at, documented, message, note};
use super::{client, who};
use crate::{Session, Transport};

mod drafts;
mod in_step;

/// Graph answering `/me` with `status` and `body`, keeping what it was asked.
struct Me {
    answer: Response,
    asked: Mutex<Vec<Request>>,
}

impl Me {
    fn answering(status: u16, body: &str) -> Self {
        let answer = Response {
            status,
            content_type: Some("application/json".to_owned()),
            retry_after: None,
            body: body.into(),
        };
        Self { answer, asked: Mutex::new(Vec::new()) }
    }
}

impl Http for Me {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        documented::hold(request);
        self.asked.lock().unwrap().push(request.clone());
        Ok(self.answer.clone())
    }
}

fn identity(email: &str, name: Option<&str>) -> Identity {
    Identity { email: Some(email.to_owned()), name: name.map(str::to_owned) }
}

#[test]
fn ore_signs_in_to_microsoft_as_a_public_client_that_can_stay_signed_in() {
    let client = client("ore-client".to_owned());
    assert!(client.authorize.starts_with("https://login.microsoftonline.com/common/"));
    assert_eq!((client.secret, client.revoke), (None, None));
    assert!(client.scopes.iter().any(|scope| scope == "offline_access"), "or no refresh token comes");
    assert!(["Mail.ReadWrite", "Mail.Send"].iter().all(|scope| client.scopes.iter().any(|s| s == scope)));
}

#[test]
fn whoever_signed_in_is_their_mail_address_as_graph_says_with_the_access_token_handed_out() {
    let graph = Me::answering(
        200,
        r#"{"displayName":" Nok Chaiyo ","mail":"nok@chaiyo.example","userPrincipalName":"nok@chaiyo.onmicrosoft.com"}"#,
    );
    assert_eq!(who(&graph, &Secret::new("eyJ0")), Ok(identity("nok@chaiyo.example", Some("Nok Chaiyo"))));
    let asked = graph.asked.lock().unwrap();
    assert!(asked[0].url.starts_with("https://graph.microsoft.com/v1.0/me?"));
    assert!(asked[0].headers.contains(&("Authorization", "Bearer eyJ0".to_owned())));
}

#[test]
fn an_account_with_no_mail_address_is_its_sign_in_name() {
    let graph = Me::answering(200, r#"{"displayName":"","mail":null,"userPrincipalName":"nok@outlook.com"}"#);
    assert_eq!(who(&graph, &Secret::new("eyJ0")), Ok(identity("nok@outlook.com", None)));
    let nameless = Me::answering(200, r#"{"userPrincipalName":"live.com#nok"}"#);
    assert_eq!(who(&nameless, &Secret::new("eyJ0")), Ok(Identity::default()), "no address at all");
}

#[test]
fn a_token_graph_turns_down_asks_the_person_to_sign_in_again() {
    let graph = Me::answering(401, r#"{"error":{"code":"InvalidAuthenticationToken","message":"Expired."}}"#);
    assert!(matches!(who(&graph, &Secret::new("eyJ0")), Err(ServerError::SignInRefused(_))));
}

#[test]
fn an_account_is_read_a_folder_at_a_time_the_inbox_first() {
    let graph = Graph::new();
    graph.folder("f-paid", "Paid", "f-inbox");
    let mut session = account(&graph).session();

    let mailboxes = session.mailboxes().unwrap();
    let scopes = session.scopes(&mailboxes);

    assert_eq!(scopes[0], SyncScope::Mailbox(RemoteMailboxId::new("f-inbox")));
    assert_eq!(scopes.len(), mailboxes.len());
    assert!(mailboxes.iter().any(|mailbox| mailbox.role == MailboxRole::Sent));
    let whole = session.sync(&SyncScope::Account, &SyncState::default());
    assert!(matches!(whole, Err(ServerError::Refused(_))), "{whole:?}");
}

/// Sync's session lists them with each full pass; the search's and the survey's go by that.
#[test]
fn an_accounts_sessions_go_by_one_listing_of_its_folders() {
    let graph = Graph::new();
    let id = graph.put(&message("ploy@example.com", "Hi", "hi@x"), "f-inbox", at(1_796_600_000));
    let account = account(&graph);
    // The first level of folders is listed in a batch, with the folders Graph names.
    let listing = |request: &Request| String::from_utf8_lossy(&request.body).contains("/me/mailFolders?");
    let listings = || graph.asked().iter().filter(|request| listing(request)).count();

    account.session().mailboxes().unwrap();
    let read = account.session().refetch(&[RemoteRef::new(id.as_str())]).unwrap();
    account.session().survey(&SyncState::default()).unwrap();

    assert_eq!(read[0].upserts[0].reference.as_str(), id);
    assert_eq!(listings(), 1);
}

#[test]
fn mail_outlook_sent_is_in_sent_already() {
    let graph = Graph::new();
    let mut transport = account(&graph).transport();
    let built = note(Vec::new());

    transport.send(&built).unwrap();
    transport.file_sent(&built, &RemoteMailboxId::new("f-sentitems")).unwrap();

    assert_eq!(graph.ids_in("f-sentitems").len(), 1, "filed once, by Outlook");
}
