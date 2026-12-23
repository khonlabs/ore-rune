//! Asking Microsoft Graph on an account's behalf, and what its refusals mean for the account
//! ([`ServerError`]).
//!
//! Every request carries the account's access token, and asks for ids that stay the same when a
//! message moves (`Prefer: IdType="ImmutableId"`): the name Ore keeps for a message, and each
//! change on its way that names it, outlive any move made here or elsewhere. A token Graph turns
//! down is traded for a new one and the request asked once more. A request for what Graph keeps
//! nothing of is answered with nothing, for the caller to say what that means.
//!
//! Requests for many messages go in JSON batches ([`batch`]). Outlook runs a few of an account's
//! requests at once and turns the rest of a batch away for the moment: those are asked again in
//! the next batch, for as long as each batch gets one done.
//!
//! A request whose answer never came may have been done: asked again, most do nothing more, and
//! their failure is Outlook unavailable for now. One that makes something (a message sent, a draft,
//! a file added to one) says so instead ([`Api::create`]): asked twice, it makes two.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use jiff::SignedDuration;
use ore_core::{Secret, ServerError};
use ore_net::{FetchError, Http, Method, Request, Response};
use ore_oauth::{AccessTokens, Identity};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::batch::{self, Answer, Item};
use crate::session::too_long;
use crate::{SendError, Timer};

/// Where Graph answers, and the version of it Ore speaks.
pub(super) const ROOT: &str = "https://graph.microsoft.com/v1.0";
/// What every request prefers: ids that outlive moves.
pub(super) const IMMUTABLE_IDS: &str = "IdType=\"ImmutableId\"";

/// What a path segment or a query's value keeps as it is: what an address never needs escaped (RFC
/// 3986 §2.3). A `+` in a search stays a `+`.
const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// Codes Graph gives a request a person who signed in didn't allow Ore to make.
const DENIED: [&str; 3] = ["ErrorAccessDenied", "AccessDenied", "Authorization_RequestDenied"];
/// Codes Graph gives an account it keeps no mailbox of: a work account whose organization keeps
/// its mail elsewhere, or none.
const NO_MAILBOX: [&str; 3] = ["MailboxNotEnabledForRESTAPI", "MailboxNotSupportedForRESTAPI", "MailboxNotFound"];
/// Codes Graph gives a delta round it no longer knows.
const EXPIRED: [&str; 3] = ["syncStateNotFound", "syncStateInvalid", "resyncRequired"];

/// What Graph answered a request for what it keeps.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Got<T> {
    Found(T),
    /// It keeps nothing there, or no longer does.
    Missing,
    /// It no longer knows the delta round the request went on with: it forgot it, or the folder's
    /// changes since outgrew it.
    Expired,
}

/// How an upload session took what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Taken {
    /// It has the file up to this byte, and waits for the rest; none when it doesn't say.
    UpTo(Option<usize>),
    /// It has the file whole, and added it to its message.
    Whole,
    /// It didn't expect those bytes: it has them, or lacks some before them.
    Elsewhere,
    /// It failed, or never answered: it may do better soon.
    Failed(ServerError),
    /// It takes no more, for this reason.
    Refused(ServerError),
}

/// One page of a collection Graph lists, with the link to the next, or, at the end of a delta
/// round, the link the next round starts from.
#[derive(Debug, Deserialize)]
pub(super) struct Page<T> {
    #[serde(default = "Vec::new")]
    pub value: Vec<T>,
    #[serde(rename = "@odata.nextLink", default)]
    pub next_link: Option<String>,
    #[serde(rename = "@odata.deltaLink", default)]
    pub delta_link: Option<String>,
}

/// The way to an account's mailbox on Graph. Each clone asks with the same access token.
#[derive(Clone)]
pub(crate) struct Api {
    http: Arc<dyn Http>,
    tokens: Arc<AccessTokens>,
    timer: Arc<dyn Timer>,
}

impl Api {
    pub fn new(http: Arc<dyn Http>, tokens: Arc<AccessTokens>, timer: Arc<dyn Timer>) -> Self {
        Self { http, tokens, timer }
    }

    /// What Graph keeps `at`, read as `T`: at a path under its root, or a link it handed out. A
    /// collection comes a page of at most `page` items at a time, when that is given.
    pub fn read<T: DeserializeOwned>(&self, at: &str, page: Option<usize>) -> Result<Got<T>, ServerError> {
        let prefer = match page {
            Some(size) => format!("{IMMUTABLE_IDS}, odata.maxpagesize={size}"),
            None => IMMUTABLE_IDS.to_owned(),
        };
        let request = Request::get(url(at)?).header("Accept", "application/json").header("Prefer", prefer);
        Ok(match got(self.send(request)?)? {
            Got::Found(body) => Got::Found(read(&body)?),
            Got::Missing => Got::Missing,
            Got::Expired => Got::Expired,
        })
    }

    /// What Graph keeps `at`, read as `T`: none when it keeps nothing there.
    pub fn get<T: DeserializeOwned>(&self, at: &str) -> Result<Option<T>, ServerError> {
        Ok(match self.read(at, None)? {
            Got::Found(found) => Some(found),
            Got::Missing | Got::Expired => None,
        })
    }

    /// The bytes Graph keeps at `path`, up to `most`, as they are: none when it keeps nothing there.
    pub fn bytes(&self, path: &str, most: u64) -> Result<Option<Vec<u8>>, ServerError> {
        let request = Request::get(url(path)?).header("Prefer", IMMUTABLE_IDS).taking(most);
        Ok(match got(self.send(request)?)? {
            Got::Found(bytes) => Some(bytes),
            Got::Missing | Got::Expired => None,
        })
    }

    /// Deletes what `path` names: whether Graph had it.
    pub fn delete(&self, path: &str) -> Result<bool, ServerError> {
        let request = Request::new(Method::Delete, url(path)?).header("Prefer", IMMUTABLE_IDS);
        Ok(matches!(got(self.send(request)?)?, Got::Found(_)))
    }

    /// Has Graph make something at `path` from `body`, of `content_type`: what it answered.
    /// Uncertain when the answer never came, or Graph failed on its way: it may have made it.
    pub fn create(&self, path: &str, content_type: &str, body: Vec<u8>) -> Result<Vec<u8>, SendError> {
        let url = url(path).map_err(SendError::TurnedBack)?;
        let request = Request::post(url).header("Prefer", IMMUTABLE_IDS).body(content_type, body);
        let response = self.ask(request)?;
        match response.status {
            200..=299 => Ok(response.body),
            // Busy for a moment: Outlook turned it away before doing anything.
            503 => Err(SendError::TurnedBack(refusal(503, said(&response.body), Asked::Alone))),
            status @ 500.. => Err(SendError::Uncertain(format!("Outlook failed taking it in ({status})."))),
            status => Err(SendError::TurnedBack(refusal(status, said(&response.body), Asked::Alone))),
        }
    }

    /// Hands the upload session at `link` the bytes of `file` that `piece` names.
    pub fn put(&self, link: &str, file: &[u8], piece: Range<usize>) -> Taken {
        let range = format!("bytes {}-{}/{}", piece.start, piece.end - 1, file.len());
        let request = Request::new(Method::Put, link).header("Content-Range", range);
        self.session(request.body("application/octet-stream", &file[piece]))
    }

    /// Asks the upload session at `link` how far its file has come.
    pub fn how_far(&self, link: &str) -> Taken {
        self.session(Request::get(link))
    }

    /// What an upload session answers `request`, which its link lets in by itself: the account's
    /// token never goes with it.
    fn session(&self, request: Request) -> Taken {
        if !request.url.starts_with("https://") {
            let why = "Outlook pointed Ore somewhere it can’t send a file safely.".to_owned();
            return Taken::Refused(ServerError::Garbled(why));
        }
        let response = match self.http.send(&request) {
            Ok(response) => response,
            Err(error) => return Taken::Failed(asked_again(unanswered(&request, error))),
        };
        match response.status {
            201 => Taken::Whole,
            200..=299 => Taken::UpTo(expected_next(&response.body)),
            416 => Taken::Elsewhere,
            // The session's leave ran out, or Outlook forgot it: the message goes again later.
            401 | 403 | 404 => Taken::Refused(ServerError::Unavailable("Outlook stopped taking the file.".to_owned())),
            status @ (408 | 500..) => Taken::Failed(refusal(status, said(&response.body), Asked::InBatch)),
            status => Taken::Refused(refusal(status, said(&response.body), Asked::InBatch)),
        }
    }

    /// Waits `how_long` on the thread that asks.
    pub fn wait(&self, how_long: SignedDuration) {
        self.timer.wait(how_long);
    }

    /// What Graph answers each of `items`, asked in batches, in the order asked. One Graph turned
    /// away for the moment (too many at once, a server busy for a moment) is asked again in the
    /// next batch, for as long as each batch gets one done; why it was turned away then fails them
    /// all.
    pub fn batch(&self, items: &[Item]) -> Result<Vec<Answer>, ServerError> {
        let mut answers: Vec<Option<Answer>> = vec![None; items.len()];
        let mut waiting: Vec<usize> = (0..items.len()).collect();
        while !waiting.is_empty() {
            let asked: Vec<usize> = waiting.drain(..waiting.len().min(batch::MOST)).collect();
            let batch: Vec<&Item> = asked.iter().map(|&index| &items[index]).collect();
            let mut turned_away = Vec::new();
            for (index, answer) in asked.iter().zip(self.ask_batch(&batch)?) {
                if is_turned_away(answer.status) {
                    turned_away.push((*index, answer));
                } else {
                    answers[*index] = Some(answer);
                }
            }
            if let Some((_, answer)) = turned_away.last().filter(|_| turned_away.len() == asked.len()) {
                return Err(refusal(answer.status, said(&answer.body), Asked::InBatch));
            }
            let again: Vec<usize> = turned_away.into_iter().map(|(index, _)| index).collect();
            waiting.splice(0..0, again);
        }
        Ok(answers.into_iter().flatten().collect())
    }

    fn ask_batch(&self, items: &[&Item]) -> Result<Vec<Answer>, ServerError> {
        let request = Request::post(format!("{ROOT}/$batch"))
            .header("Accept", "application/json")
            .header("Prefer", IMMUTABLE_IDS)
            .body("application/json", batch::write(items));
        let response = self.send(request)?;
        if !response.is_success() {
            return Err(refusal(response.status, said(&response.body), Asked::Alone));
        }
        batch::read(&response.body, items.len())
    }

    /// `request` sent with the account's access token, for a request asked again as safely as once.
    fn send(&self, request: Request) -> Result<Response, ServerError> {
        self.ask(request).map_err(asked_again)
    }

    /// `request` sent with the account's access token. One Graph turns down (it ran out early, or
    /// was taken back) is traded for a new one, and the request sent once more: Graph turned it
    /// down before doing anything.
    fn ask(&self, mut request: Request) -> Result<Response, SendError> {
        let token = self.tokens.token().map_err(SendError::TurnedBack)?;
        let authorization = request.headers.len();
        request.headers.push(("Authorization", bearer(&token)));
        let response = self.http.send(&request).map_err(|error| unanswered(&request, error))?;
        if response.status != 401 {
            return Ok(response);
        }
        self.tokens.rejected(&token);
        request.headers[authorization].1 = bearer(&self.tokens.token().map_err(SendError::TurnedBack)?);
        self.http.send(&request).map_err(|error| unanswered(&request, error))
    }
}

/// Who `access` lets Ore in as: see [`super::who`].
pub(super) fn who(http: &dyn Http, access: &Secret) -> Result<Identity, ServerError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Me {
        display_name: Option<String>,
        mail: Option<String>,
        user_principal_name: Option<String>,
    }
    let request = Request::get(format!("{ROOT}/me{}", query(&[("$select", "displayName,mail,userPrincipalName")])))
        .header("Authorization", bearer(access));
    let response = http.send(&request).map_err(|error| asked_again(unanswered(&request, error)))?;
    let me: Me = match got(response)? {
        Got::Found(body) => read(&body)?,
        Got::Missing | Got::Expired => {
            return Err(ServerError::Refused("Microsoft didn’t say who signed in.".to_owned()));
        }
    };
    let address = |name: Option<String>| name.map(|name| name.trim().to_owned()).filter(|name| name.contains('@'));
    Ok(Identity {
        email: address(me.mail).or_else(|| address(me.user_principal_name)),
        name: me.display_name.map(|name| name.trim().to_owned()).filter(|name| !name.is_empty()),
    })
}

/// `id`, one of Graph's names, as a segment of a path.
pub(super) fn segment(id: &str) -> impl fmt::Display + '_ {
    utf8_percent_encode(id, UNRESERVED)
}

/// What a query with `pairs` adds to a path: none for none.
pub(super) fn query(pairs: &[(&str, &str)]) -> String {
    let pairs: Vec<String> =
        pairs.iter().map(|(name, value)| format!("{name}={}", utf8_percent_encode(value, UNRESERVED))).collect();
    if pairs.is_empty() { String::new() } else { format!("?{}", pairs.join("&")) }
}

/// `value` inside an OData string literal: a quote written twice.
pub(super) fn literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// `body`, JSON Graph answered, read as `T`.
pub(super) fn read<T: DeserializeOwned>(body: &[u8]) -> Result<T, ServerError> {
    serde_json::from_slice(body)
        .map_err(|_| ServerError::Garbled("Outlook answered in a way Ore couldn’t read.".to_owned()))
}

/// The byte an upload session waits for next, as `body`, its answer, says: the start of the first range
/// it lists (`"26214400-"`, or the number alone).
fn expected_next(body: &[u8]) -> Option<usize> {
    #[derive(Deserialize)]
    struct Session {
        // Outlook writes it either way: <https://github.com/microsoftgraph/msgraph-sdk-serviceissues/issues/39>.
        #[serde(rename = "nextExpectedRanges", alias = "NextExpectedRanges")]
        ranges: Vec<String>,
    }
    let session: Session = serde_json::from_slice(body).ok()?;
    session.ranges.first()?.split('-').next()?.trim().parse().ok()
}

/// What `answer`, one of a batch's, brought: what Graph said when it did as asked, none when it
/// keeps nothing there. Any other refusal, in the account's terms.
pub(super) fn found(answer: Answer) -> Result<Option<Vec<u8>>, ServerError> {
    let response = Response { status: answer.status, content_type: None, body: answer.body };
    match response.status {
        200..=299 => Ok(Some(response.body)),
        status => match said(&response.body) {
            said if status == 404 && !is_no_mailbox(said.as_ref()) => Ok(None),
            said => Err(refusal(status, said, Asked::InBatch)),
        },
    }
}

/// Where `at` is asked: a path under Graph's root, or a link Graph handed out, which never leads
/// anywhere but Graph.
fn url(at: &str) -> Result<String, ServerError> {
    if at.starts_with('/') {
        Ok(format!("{ROOT}{at}"))
    } else if at.strip_prefix(ROOT).is_some_and(|rest| rest.starts_with('/')) {
        Ok(at.to_owned())
    } else {
        Err(ServerError::Garbled("Outlook pointed Ore somewhere other than Microsoft Graph.".to_owned()))
    }
}

fn bearer(token: &Secret) -> String {
    format!("Bearer {}", token.expose())
}

/// What `response` brought: what Graph said when it did as asked; nothing when it keeps nothing
/// there, or no longer knows the delta round asked on.
fn got(response: Response) -> Result<Got<Vec<u8>>, ServerError> {
    let said = said(&response.body);
    let code = said.as_ref().map_or("", |said| said.code.as_str());
    match response.status {
        200..=299 => Ok(Got::Found(response.body)),
        status if status == 410 || EXPIRED.iter().any(|expired| expired.eq_ignore_ascii_case(code)) => Ok(Got::Expired),
        404 if !is_no_mailbox(said.as_ref()) => Ok(Got::Missing),
        status => Err(refusal(status, said, Asked::Alone)),
    }
}

/// How Graph says why it turned a request down (OData's JSON error format).
#[derive(Deserialize)]
struct Refusal {
    error: Said,
}

#[derive(Deserialize)]
struct Said {
    #[serde(default)]
    code: String,
    #[serde(default)]
    message: String,
}

fn said(body: &[u8]) -> Option<Said> {
    serde_json::from_slice::<Refusal>(body).ok().map(|refusal| refusal.error)
}

fn is_coded(said: Option<&Said>, codes: &[&str]) -> bool {
    said.is_some_and(|said| codes.iter().any(|code| code.eq_ignore_ascii_case(&said.code)))
}

fn is_no_mailbox(said: Option<&Said>) -> bool {
    is_coded(said, &NO_MAILBOX)
}

/// Whether Graph turned a request of a batch away for the moment, to be asked again: too many at
/// once, a token that ran out meanwhile, a server busy or failing for a moment.
fn is_turned_away(status: u16) -> bool {
    matches!(status, 401 | 429 | 500..)
}

/// Where a request Graph turned down was asked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    Alone,
    /// In a batch, which itself got past the account's sign-in: a refusal there is about what the
    /// request asked for.
    InBatch,
}

/// What Graph turning a request down with `status`, saying `said`, means for the account.
fn refusal(status: u16, said: Option<Said>, asked: Asked) -> ServerError {
    let message = said.as_ref().map(|said| said.message.trim()).filter(|message| !message.is_empty());
    let why = |otherwise: String| message.map_or(otherwise, str::to_owned);
    match status {
        401 => ServerError::SignInRefused("Microsoft no longer lets Ore reach this account’s mail.".to_owned()),
        // The person didn't allow Ore all it asked for when they signed in.
        403 if asked == Asked::Alone && is_coded(said.as_ref(), &DENIED) => ServerError::SignInRefused(
            "Microsoft didn’t let Ore read and organize this account’s mail: sign in again, and allow it.".to_owned(),
        ),
        413 => ServerError::Refused("The message is larger than Outlook takes.".to_owned()),
        429 => ServerError::RateLimited("Outlook asked Ore to slow down for a while.".to_owned()),
        _ if is_no_mailbox(said.as_ref()) => ServerError::Refused(
            "This account has no Outlook mailbox Ore can reach: its organization keeps its mail elsewhere.".to_owned(),
        ),
        500.. => ServerError::Unavailable(why(format!("Outlook isn’t answering right now ({status})."))),
        _ => ServerError::Refused(why(format!("Outlook answered {status}."))),
    }
}

/// What no answer from Graph to `request` means: not asked, Outlook unavailable for now; asked, with the answer
/// lost on the way, uncertain; answered at a length Ore won't read, refused.
fn unanswered(request: &Request, error: FetchError) -> SendError {
    match error {
        FetchError::TooLarge => SendError::TurnedBack(too_long("Outlook", request)),
        FetchError::Unanswered(why) => SendError::Uncertain(format!("Outlook’s answer never came: {why}")),
        error => SendError::TurnedBack(ServerError::Unavailable(error.to_string())),
    }
}

/// What a request comes to where asking it again does no more than asking once: one that may have
/// been done is asked again later, Outlook being unavailable for now.
pub(super) fn asked_again(error: SendError) -> ServerError {
    match error {
        SendError::TurnedBack(error) => error,
        SendError::Uncertain(why) => ServerError::Unavailable(why),
    }
}

#[cfg(test)]
mod tests;
