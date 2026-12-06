use std::sync::Mutex;

use ore_core::{Secret, ServerError};
use ore_net::{FetchError, Http, Request, Response};
use ore_oauth::Identity;

use super::{client, who};

/// Graph answering `/me` with `status` and `body`, keeping what it was asked.
struct Me {
    answer: Response,
    asked: Mutex<Vec<Request>>,
}

impl Me {
    fn answering(status: u16, body: &str) -> Self {
        let answer = Response { status, content_type: Some("application/json".to_owned()), body: body.into() };
        Self { answer, asked: Mutex::new(Vec::new()) }
    }
}

impl Http for Me {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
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
