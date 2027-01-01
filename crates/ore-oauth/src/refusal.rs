//! Why a service's sign-in turned the person, or Ore, down: a kind for each thing it comes to for
//! them, read from the code OAuth gives the refusal (RFC 6749 §4.1.2.1 and §5.2, OpenID Connect
//! Core §3.1.2.6), and told in Ore's own words. What a service writes beside the code is for whoever
//! made the app, numbered, traced and dated, and may change at any time: Microsoft has no app go by
//! it (<https://learn.microsoft.com/en-us/entra/identity-platform/reference-error-codes>).

use ore_core::ServerError;

/// The kinds of refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// What the account signed in with is no longer good: it ran out, was taken back, or went with
    /// a password changed.
    Ended,
    /// The service has something for the person to do or read on its page: confirm who they are,
    /// or renew a password.
    StepWanted,
    /// Nobody has allowed Ore what it asks: neither the person, nor whoever decides for their
    /// organization.
    ConsentMissing,
    /// Ore isn't let in to the account, whatever the person themselves allows.
    ShutOut,
    /// The service doesn't take the client Ore asks as: it was deleted, or its secret changed. The
    /// person may sign in through another.
    ClientGone,
    /// The service is too busy, or failed on its own.
    Busy,
    /// The service made nothing of how Ore asked, whoever signs in.
    Misasked,
}

/// What Microsoft says beside `invalid_grant` when the person is wanted on its page, to do something
/// there or read why they can't go on for now: classes its own library tells apart
/// (<https://learn.microsoft.com/en-us/entra/msal/dotnet/advanced/exceptions/msal-error-handling>).
const WANTED_ON_THE_PAGE: [&str; 4] = ["basic_action", "additional_action", "message_only", "user_password_expired"];

impl Refusal {
    /// The kind of refusal OAuth's `error` is, with the `suberror` Microsoft gives some beside it.
    /// Microsoft's: <https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-auth-code-flow>;
    /// Google's: <https://developers.google.com/identity/protocols/oauth2/native-app>.
    pub(crate) fn of(error: &str, suberror: Option<&str>) -> Self {
        match (error, suberror) {
            ("consent_required", _) | (_, Some("consent_required")) => Self::ConsentMissing,
            ("interaction_required" | "login_required", _) => Self::StepWanted,
            ("invalid_grant", Some(beside)) if WANTED_ON_THE_PAGE.contains(&beside) => Self::StepWanted,
            ("invalid_grant", _) => Self::Ended,
            ("unauthorized_client" | "access_denied" | "admin_policy_enforced", _) => Self::ShutOut,
            ("invalid_client" | "deleted_client", _) => Self::ClientGone,
            ("temporarily_unavailable" | "server_error", _) => Self::Busy,
            _ => Self::Misasked,
        }
    }

    /// What to tell the person of `service` refusing, as a sentence. What to do about it is said by
    /// where it shows: to reconnect the account, or that Ore tries again.
    pub(crate) fn told(self, service: &str) -> String {
        match self {
            Self::Ended => format!("{service} has ended this sign-in."),
            Self::StepWanted => format!("{service} wants another step from you on its page."),
            Self::ConsentMissing => format!("{service} wants you, or your organization, to allow Ore first."),
            Self::ShutOut => {
                format!("{service} doesn’t let Ore in to this account: your organization may have to allow it.")
            }
            Self::ClientGone => {
                format!(
                    "{service} no longer takes the client Ore signs in with: it was deleted, or its secret changed."
                )
            }
            Self::Busy => format!("{service} can’t sign you in right now."),
            Self::Misasked => format!("{service} didn’t take the way Ore asked to sign in."),
        }
    }

    /// What `service` refusing Ore a token means for the account. Without one nothing can be asked
    /// for it, so each stops everything ([`ServerError::stops_all`]): for the person to sign in
    /// again where that moves it on, and for now where it is nothing of theirs to change.
    pub(crate) fn stops(self, service: &str) -> ServerError {
        let why = self.told(service);
        match self {
            Self::Ended | Self::StepWanted | Self::ConsentMissing | Self::ClientGone => ServerError::SignInRefused(why),
            Self::ShutOut | Self::Busy | Self::Misasked => ServerError::Unavailable(why),
        }
    }
}

#[cfg(test)]
mod tests;
