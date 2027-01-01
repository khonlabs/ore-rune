//! The clients people sign in to Google through: what Google's sign-in is asked as each of them
//! ([`client`]), and the file Google gives whoever registers one ([`read`]), the one thing Ore takes a
//! client from. The person chooses theirs; that of Ore's founder comes sealed with Ore.

use ore_core::Secret;
use ore_core::adding::GoogleClient;
use ore_oauth::Client;
use serde::Deserialize;

/// Google's page people sign in on.
const AUTHORIZE: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// Where Google trades codes and refresh tokens for access tokens.
const TOKEN: &str = "https://oauth2.googleapis.com/token";
/// What lets Ore read, send and file the person's mail.
const MAIL_SCOPE: &str = "https://www.googleapis.com/auth/gmail.modify";
/// What Ore asks Google to let it do: say who signed in, and by what name; read, send and file
/// their mail (mail deleted from Gmail goes to its Trash, which Gmail empties itself); see and
/// change the events on their calendars, and which calendars are in their list and how they show;
/// see their calendar settings; and see when the people they invite are busy, on the calendars they
/// may see.
const SCOPES: [&str; 8] = [
    "openid",
    "email",
    "profile",
    MAIL_SCOPE,
    "https://www.googleapis.com/auth/calendar.events",
    "https://www.googleapis.com/auth/calendar.calendarlist",
    "https://www.googleapis.com/auth/calendar.settings.readonly",
    "https://www.googleapis.com/auth/calendar.events.freebusy",
];

/// The longest a client's file is, and many times over.
pub const LONGEST_FILE: u64 = 64 * 1024;

/// Google, as `registered`, a desktop app there, asks it.
pub fn client(registered: &GoogleClient) -> Client {
    Client {
        service: "Google",
        authorize: AUTHORIZE.to_owned(),
        token: TOKEN.to_owned(),
        id: registered.id.clone(),
        secret: Some(registered.secret.clone()),
        scopes: SCOPES.map(str::to_owned).to_vec(),
        mail_scope: Some(MAIL_SCOPE.to_owned()),
    }
}

/// The page that turns the Gmail API on for `registered`: an API is on for a Google Cloud project, and a
/// client's id begins with its project's number.
pub fn gmail_api_page(registered: &GoogleClient) -> String {
    let project = registered.id.split(|c: char| !c.is_ascii_digit()).next().unwrap_or_default();
    format!("https://console.cloud.google.com/apis/library/gmail.googleapis.com?project={project}")
}

/// What Google writes in the file of something its projects sign in with.
#[derive(Deserialize)]
struct Written {
    /// A desktop app's client.
    installed: Option<Installed>,
    /// A web server's client.
    web: Option<serde::de::IgnoredAny>,
    /// What else a file is of: “service_account”, or “authorized_user”.
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct Installed {
    client_id: Option<String>,
    client_secret: Option<String>,
    project_id: Option<String>,
}

/// The client `file` is of, as Google writes it when a desktop app is registered; or what to tell the
/// person it is instead, and what to choose.
pub fn read(file: &[u8]) -> Result<GoogleClient, String> {
    let written: Written = serde_json::from_slice(file)
        .map_err(|_| "This isn’t an OAuth client’s JSON file, as Google Cloud gives one to download.".to_owned())?;
    let filled = |text: Option<String>| text.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty());
    match written {
        Written { installed: Some(installed), .. } => {
            let id =
                filled(installed.client_id).ok_or("This file names no client. Download it from Google Cloud again.")?;
            let secret = filled(installed.client_secret).ok_or(
                "This file has no client secret: Google leaves it out once the client is made. Add a new secret to the \
                 client in Google Cloud, or make another client, and download its file then.",
            )?;
            Ok(GoogleClient { id, secret: Secret::new(secret), project: filled(installed.project_id) })
        }
        Written { web: Some(_), .. } => {
            Err("This client is a web application’s. Make one in Google Cloud of the type Desktop app.".to_owned())
        }
        Written { kind: Some(kind), .. } if kind == "service_account" => {
            Err("This is a service account’s key, which can’t sign in to your mail. Make an OAuth client in Google \
             Cloud of the type Desktop app."
                .to_owned())
        }
        _ => {
            Err("This isn’t the file of an OAuth client. Make one in Google Cloud of the type Desktop app.".to_owned())
        }
    }
}

#[cfg(test)]
mod tests;
