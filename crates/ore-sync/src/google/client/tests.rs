use super::*;

/// The file Google gives for a desktop app's client, as its console writes it.
const DESKTOP: &str = r#"{"installed":{"client_id":"1-a.apps.googleusercontent.com","project_id":"my-mail",
    "auth_uri":"https://accounts.google.com/o/oauth2/auth","token_uri":"https://oauth2.googleapis.com/token",
    "auth_provider_x509_cert_url":"https://www.googleapis.com/oauth2/v1/certs","client_secret":"GOCSPX-shh",
    "redirect_uris":["http://localhost"]}}"#;

#[test]
fn a_desktop_apps_file_is_a_client_people_sign_in_through() {
    let registered = read(DESKTOP.as_bytes()).unwrap();
    assert_eq!(
        registered,
        GoogleClient {
            id: "1-a.apps.googleusercontent.com".to_owned(),
            secret: Secret::new("GOCSPX-shh"),
            project: Some("my-mail".to_owned()),
        }
    );
    let client = client(&registered);
    assert_eq!(
        (client.id.as_str(), client.secret),
        ("1-a.apps.googleusercontent.com", Some(Secret::new("GOCSPX-shh")))
    );
    // Google's own addresses, whatever the file says: one made up must not send a sign-in elsewhere.
    assert_eq!((client.authorize.as_str(), client.token.as_str()), (AUTHORIZE, TOKEN));
    assert!(client.scopes.iter().any(|scope| Some(scope) == client.mail_scope.as_ref()));
}

#[test]
fn any_other_file_is_told_for_what_it_is() {
    let told = |file: &str| read(file.as_bytes()).unwrap_err();
    assert!(told("PK\u{3}\u{4}").starts_with("This isn’t an OAuth client’s JSON file"));
    assert!(told("[]").starts_with("This isn’t an OAuth client’s JSON file"));
    assert!(told("{}").starts_with("This isn’t the file of an OAuth client."));
    assert!(told(r#"{"web":{"client_id":"1-a","client_secret":"shh"}}"#).contains("web application’s"));
    assert!(told(r#"{"type":"service_account","project_id":"p"}"#).contains("service account’s key"));
    assert!(told(r#"{"installed":{"client_id":"1-a"}}"#).contains("no client secret"));
    assert!(told(r#"{"installed":{"client_id":" ","client_secret":"shh"}}"#).contains("names no client"));
}
