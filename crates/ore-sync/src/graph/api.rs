//! Asking Microsoft Graph on an account's behalf, and what its refusals mean for the account
//! ([`ServerError`]).
//!
//! Every request carries the account's access token, and asks for ids that stay the same when a
//! message moves (`Prefer: IdType="ImmutableId"`): the name Ore keeps for a message, and each
//! change on its way that names it, outlive any move made here or elsewhere. A search alone goes
//! without: Graph has only ids that change with a move for what one finds ([`Api::find`]). A token
//! Graph turns down is traded for a new one and the request asked once more. A request for what Graph
//! keeps nothing of is answered with nothing, for the caller to say what that means.
//!
//! Outlook runs a few of an account's requests at once: all of them, from whichever worker, go
//! through one [`Gate`], the person's first. One it turns away for the moment all the same is asked
//! again as soon as it says ([`Tries`]), and one it fails at, or that ran into someone else's change,
//! a moment later. Requests for many messages go in JSON batches ([`batch`]), each of which has an
//! answer of its own ([`Outcome`]).
//!
//! What Graph won't do, or fails at however often it is asked, may be about the one message asked for,
//! or about the account. Its codes don't tell: it denies a message Exchange keeps out of reach in the
//! words it has for an account that never let Ore in. So the Inbox is asked for, which every account
//! has ([`Api::stands`]): with that given, only what was asked for failed, and everything else goes on.
//!
//! A request whose answer never came may have been done: asked again, most do nothing more, and
//! their failure is Outlook unavailable for now. One that makes something (a message sent, a draft,
//! a file added to one) says so instead ([`Api::create`], [`Api::entrust`]): asked twice, it makes two.

use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use ore_core::{Secret, ServerError};
use ore_net::{Http, Method, Request, Response, TAKING_IN};
use ore_oauth::{AccessTokens, Identity};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;

use super::batch::{self, Item};
use super::gate::{Gate, Sent};
use super::verdict::{Verdict, judge};
use crate::quota::{Priority, TRIES};
use crate::web::{self, bearer};
pub(super) use crate::web::{asked_again, query, segment};
use crate::{SendError, Timer};

/// What people know the service as.
const OUTLOOK: &str = "Outlook";
/// Where Graph answers, and the version of it Ore speaks.
pub(super) const ROOT: &str = "https://graph.microsoft.com/v1.0";
/// The header field that lets a request in.
const AUTHORIZATION: &str = "Authorization";
/// What every request but a search prefers: ids that outlive moves.
pub(super) const IMMUTABLE_IDS: &str = "IdType=\"ImmutableId\"";
/// The most ids Graph translates at a time.
const MOST_TRANSLATED: usize = 1_000;
/// What Graph answers what it took on, and does after.
const ACCEPTED: u16 = 202;

/// How long each wait is before Outlook is asked again for what it failed at, or what someone else
/// was changing: past the last, it is given up.
const WAITS: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(3)];

/// What Graph answered a request for what it keeps.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Got<T> {
    Found(T),
    /// It keeps nothing there, or no longer does.
    Missing,
    /// It no longer knows the link the request went on at: a delta round it forgot, or a list it
    /// lost its place in.
    Expired,
}

/// What came of one request of a batch: what Graph said as it did it, none when it keeps nothing
/// there; or why it wouldn't, or couldn't however often it was asked, which says nothing of the rest
/// ([`ServerError::stops_all`] is false).
pub(super) type Outcome = Result<Option<Vec<u8>>, ServerError>;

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
    pub value: Vec<T>,
    #[serde(rename = "@odata.nextLink", default)]
    pub next_link: Option<String>,
    #[serde(rename = "@odata.deltaLink", default)]
    pub delta_link: Option<String>,
}

/// The way to an account's mailbox on Graph. Each clone asks with the same access token, through the
/// same gate.
#[derive(Clone)]
pub(crate) struct Api {
    http: Arc<dyn Http>,
    tokens: Arc<AccessTokens>,
    gate: Gate,
    /// Whom what is asked through it is for.
    priority: Priority,
}

/// One request made and answered.
struct Exchanged {
    response: Response,
    verdict: Verdict,
    /// When it went.
    sent: Sent,
    /// The access token it carried.
    token: Secret,
}

/// How often a request was asked, by what kept it from being answered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Tries {
    /// How often it was turned away for too many at once.
    throttled: u32,
    /// How often Outlook failed at it, or something was in its way.
    failed: usize,
    /// Whether it was asked with a new access token.
    renewed: bool,
}

impl Tries {
    /// How long to wait before the request `verdict` is of is asked again: none when it isn't to be,
    /// answered or asked often enough. One turned away for too many at once waits at the gate.
    fn again(&mut self, verdict: &Verdict) -> Option<Duration> {
        match verdict {
            Verdict::Throttled => {
                self.throttled += 1;
                (self.throttled < TRIES).then_some(Duration::ZERO)
            }
            Verdict::Failed(_) | Verdict::InTheWay(_) => {
                self.failed += 1;
                WAITS.get(self.failed - 1).copied()
            }
            _ => None,
        }
    }
}

impl Api {
    pub fn new(http: Arc<dyn Http>, tokens: Arc<AccessTokens>, timer: Arc<dyn Timer>) -> Self {
        Self { http, tokens, gate: Gate::new(timer), priority: Priority::Person }
    }

    /// The same way, for what Ore reads on its own, which goes after what the person asks.
    pub fn in_background(&self) -> Self {
        Self { priority: Priority::Background, ..self.clone() }
    }

    /// What Graph keeps `at`, read as `T`: at a path under its root, or a link it handed out. A
    /// collection comes a page of at most `page` items at a time, when that is given.
    pub fn read<T: DeserializeOwned>(&self, at: &str, page: Option<usize>) -> Result<Got<T>, ServerError> {
        let prefer = match page {
            Some(size) => format!("{IMMUTABLE_IDS}, odata.maxpagesize={size}"),
            None => IMMUTABLE_IDS.to_owned(),
        };
        self.read_by(Request::get(url(at)?).header("Prefer", prefer), at)
    }

    /// The page of what a search finds `at`, its path under Graph's root or the link it handed out for the
    /// next, read as `T`: under ids that change with a move ([`lasting`](Self::lasting)).
    ///
    /// Graph has no others for what `$search` finds. Asked for those that last all the same, it gives these
    /// without a word, and has at times refused the search
    /// (<https://learn.microsoft.com/en-us/answers/questions/1286551/email-search-issue-with-idtype-immutableid>).
    pub fn find<T: DeserializeOwned>(&self, at: &str) -> Result<Got<T>, ServerError> {
        self.read_by(Request::get(url(at)?), at)
    }

    /// The ids that outlive moves of the messages `ids` names as a search does, by those: without the
    /// messages Graph has under no such name by now.
    pub fn lasting(&self, ids: &[&str]) -> Result<HashMap<String, String>, ServerError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Translated {
            source_id: Option<String>,
            target_id: Option<String>,
        }
        let mut lasting = HashMap::new();
        for ids in ids.chunks(MOST_TRANSLATED) {
            let body = json!({ "inputIds": ids, "sourceIdType": "restId", "targetIdType": "restImmutableEntryId" });
            let request = Request::post(format!("{ROOT}/me/translateExchangeIds"))
                .header("Accept", "application/json")
                .body("application/json", body.to_string());
            let Got::Found(body) = self.send(request)? else { continue };
            let page: Page<Translated> = read(&body)?;
            lasting.extend(page.value.into_iter().filter_map(|one| Some((one.source_id?, one.target_id?))));
        }
        Ok(lasting)
    }

    /// What Graph answers `request`, a GET of what it keeps `at`, read as `T`. Graph says that all is well
    /// before it has a list together, and writes what it then fails at into the middle of it, which nobody
    /// can read (<https://techcommunity.microsoft.com/discussions/officegraph/incomplete-json-result-from-graph-api-after-an-error-cuts-in/4105784>):
    /// it is asked again, as for any failure.
    fn read_by<T: DeserializeOwned>(&self, request: Request, at: &str) -> Result<Got<T>, ServerError> {
        let request = request.header("Accept", "application/json");
        let mut waits = WAITS.into_iter();
        loop {
            return Ok(match self.send(request.clone())? {
                Got::Found(body) => match (read(&body), waits.next()) {
                    (Err(_), Some(wait)) => {
                        self.wait(wait);
                        continue;
                    }
                    (found, _) => Got::Found(found?),
                },
                // A link leads where Graph said: what isn't there is Graph's place in the list, not the
                // list.
                Got::Missing if is_link(at) => Got::Expired,
                Got::Missing => Got::Missing,
                Got::Expired => Got::Expired,
            });
        }
    }

    /// What Graph keeps `at`, read as `T`: none when it keeps nothing there.
    pub fn get<T: DeserializeOwned>(&self, at: &str) -> Result<Option<T>, ServerError> {
        Ok(match self.read(at, None)? {
            Got::Found(found) => Some(found),
            Got::Missing | Got::Expired => None,
        })
    }

    /// The first `wanted` or more of what the list at `path` holds, or all of it: none when Graph has no such
    /// list.
    pub fn list<T: DeserializeOwned>(&self, path: &str, wanted: usize) -> Result<Option<Vec<T>>, ServerError> {
        self.get(path)?.map(|page| self.list_on(page, wanted)).transpose()
    }

    /// The first `wanted` or more of what a list holds, or all of it, `page` being its first. A page may hold
    /// fewer than were asked for, or none, though more follow: only one without a link is the last
    /// (<https://learn.microsoft.com/en-us/graph/paging>).
    pub fn list_on<T: DeserializeOwned>(&self, page: Page<T>, wanted: usize) -> Result<Vec<T>, ServerError> {
        let Page { value: mut listed, mut next_link, .. } = page;
        while let Some(next) = next_link.filter(|_| listed.len() < wanted) {
            let lost = || ServerError::Garbled("Outlook lost its place in a list.".to_owned());
            let page: Page<T> = self.get(&next)?.ok_or_else(lost)?;
            listed.extend(page.value);
            next_link = page.next_link;
        }
        Ok(listed)
    }

    /// The bytes Graph keeps at `path`, up to `most`, as they are: none when it keeps nothing there.
    pub fn bytes(&self, path: &str, most: u64) -> Result<Option<Vec<u8>>, ServerError> {
        let request = Request::get(url(path)?).header("Prefer", IMMUTABLE_IDS).taking(most);
        Ok(match self.send(request)? {
            Got::Found(bytes) => Some(bytes),
            Got::Missing | Got::Expired => None,
        })
    }

    /// Deletes what `path` names: whether Graph had it.
    pub fn delete(&self, path: &str) -> Result<bool, ServerError> {
        let request = Request::new(Method::Delete, url(path)?).header("Prefer", IMMUTABLE_IDS);
        Ok(matches!(self.send(request)?, Got::Found(_)))
    }

    /// Has Graph make something at `path` from `body`, of `content_type`: what it answered. Asked
    /// again only while Graph says it did nothing. Uncertain when the answer never came, or Graph
    /// failed on its way: it may have made it.
    pub fn create(&self, path: &str, content_type: &str, body: Vec<u8>) -> Result<Vec<u8>, SendError> {
        let gone = || {
            let why = "Outlook no longer has what this was to go with.".to_owned();
            SendError::TurnedBack(ServerError::Refused(why))
        };
        self.post(path, content_type, body)?.map(|(_, body)| body).ok_or_else(gone)
    }

    /// Has Graph take on what a post to `path` asks, which it does in its own time after: asked
    /// again as [`create`](Self::create) asks. Whether Graph had what `path` names. `202 Accepted`
    /// alone is its word that it took it on: uncertain when it says it did well in any other way.
    pub fn entrust(&self, path: &str) -> Result<bool, SendError> {
        match self.post(path, "application/json", Vec::new())? {
            Some((ACCEPTED, _)) => Ok(true),
            Some((status, _)) => {
                Err(SendError::Uncertain(format!("Outlook didn’t say whether it took it ({status}).")))
            }
            None => Ok(false),
        }
    }

    /// Posts `body`, of `content_type`, to `path`: the status and the body Graph answered as it did
    /// what that asks. None when it keeps nothing there, and did nothing.
    fn post(&self, path: &str, content_type: &str, body: Vec<u8>) -> Result<Option<(u16, Vec<u8>)>, SendError> {
        let request = Request::post(url(path).map_err(SendError::TurnedBack)?).header("Prefer", IMMUTABLE_IDS);
        // Given up on, whether it was done would be in doubt: it is waited for longer.
        let mut request = request.body(content_type, body).quiet_for(TAKING_IN);
        let mut tries = Tries::default();
        loop {
            let Exchanged { response, verdict, sent, .. } = self.exchange(&mut request, 1)?;
            if let Verdict::Failed(status) = verdict {
                return Err(SendError::Uncertain(format!("Outlook failed taking it in ({status}).")));
            }
            if let Some(wait) = tries.again(&verdict) {
                self.wait(wait);
                continue;
            }
            self.gate.taken(sent);
            return match verdict {
                Verdict::InTheWay(why) => Err(SendError::TurnedBack(ServerError::Unavailable(why))),
                verdict => match self.settle(verdict, response.body, &mut false).map_err(SendError::TurnedBack)? {
                    Got::Found(body) => Ok(Some((response.status, body))),
                    Got::Missing | Got::Expired => Ok(None),
                },
            };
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
    /// token never goes with it. It is Outlook's all the same, which counts what it is asked and how
    /// much it is handed with the rest: it goes through the gate, and no more is asked of a session
    /// that is to be left alone for longer than a request waits.
    fn session(&self, request: Request) -> Taken {
        if !request.url.starts_with("https://") {
            let why = "Outlook pointed Ore somewhere it can’t send a file safely.".to_owned();
            return Taken::Refused(ServerError::Garbled(why));
        }
        let place = match self.gate.enter(1, self.priority) {
            Ok(place) => place,
            Err(error) => return Taken::Refused(error),
        };
        let answered = self.http.send(&request).map_err(|error| web::unanswered(OUTLOOK, &request, error));
        let response = match answered.and_then(|response| web::answered(OUTLOOK, response)) {
            Ok(response) => response,
            Err(error) => return Taken::Failed(asked_again(error)),
        };
        let verdict = judge(&response);
        if verdict == Verdict::Throttled {
            self.gate.throttled(place.sent(), response.retry_after);
        } else {
            self.gate.taken(place.sent());
        }
        match (response.status, verdict) {
            (201, _) => Taken::Whole,
            (_, Verdict::Done) => Taken::UpTo(expected_next(&response.body)),
            (416, _) => Taken::Elsewhere,
            // The session's leave ran out, or Outlook forgot it: the message goes again later.
            (401 | 403 | 404, _) | (_, Verdict::Missing | Verdict::Expired | Verdict::TokenRefused) => {
                Taken::Refused(ServerError::Unavailable("Outlook stopped taking the file.".to_owned()))
            }
            (_, Verdict::Failed(status)) => Taken::Failed(not_answering(status)),
            (_, Verdict::Throttled) => Taken::Failed(slow_down()),
            (_, Verdict::InTheWay(why) | Verdict::Unread(why) | Verdict::Unserved(why)) => {
                Taken::Failed(ServerError::Unavailable(why))
            }
            (_, Verdict::Refused(why) | Verdict::Denied(why)) => Taken::Refused(ServerError::Refused(why)),
        }
    }

    /// Waits `how_long` on the thread that asks.
    pub fn wait(&self, how_long: Duration) {
        if !how_long.is_zero() {
            self.gate.wait(how_long);
        }
    }

    /// What came of each of `items`, asked in batches, in the order asked.
    pub fn batch(&self, items: &[Item]) -> Result<Vec<Outcome>, ServerError> {
        let mut outcomes: Vec<Option<Outcome>> = vec![None; items.len()];
        self.each(items, |index, outcome| outcomes[index] = Some(outcome))?;
        Ok(outcomes.into_iter().flatten().collect())
    }

    /// Asks `items` in batches, telling `came` what came of each, by where it is among them, as soon
    /// as it has. An error is what stopped them: what became of those `came` wasn't told of isn't
    /// known.
    ///
    /// Outlook turns part of a batch away where other requests go at the same time: those are asked
    /// again in the next, for as long as each batch gets one done.
    pub fn each(&self, items: &[Item], mut came: impl FnMut(usize, Outcome)) -> Result<(), ServerError> {
        let mut waiting: VecDeque<(usize, Tries)> = (0..items.len()).map(|index| (index, Tries::default())).collect();
        // How many batches in a row were turned away whole.
        let mut shut_out = 0;
        let mut stands = false;
        while !waiting.is_empty() {
            let asked: Vec<(usize, Tries)> = waiting.drain(..waiting.len().min(batch::MOST)).collect();
            let batch: Vec<&Item> = asked.iter().map(|&(index, _)| &items[index]).collect();
            let answers = self.ask_batch(&batch)?;
            shut_out = if answers.all_throttled { shut_out + 1 } else { 0 };
            if shut_out == TRIES {
                return Err(slow_down());
            }
            let mut again = Vec::new();
            let mut wait = Duration::ZERO;
            for ((index, mut tries), (verdict, body)) in asked.into_iter().zip(answers.each) {
                let next = match &verdict {
                    // Not its doing: it waits at the gate with everything else.
                    Verdict::Throttled => Some(Duration::ZERO),
                    Verdict::TokenRefused | Verdict::Denied(_) if answers.renewed && !tries.renewed => {
                        tries.renewed = true;
                        Some(Duration::ZERO)
                    }
                    verdict => tries.again(verdict),
                };
                if let Some(next) = next {
                    wait = wait.max(next);
                    again.push((index, tries));
                    continue;
                }
                match self.settle(verdict, body, &mut stands) {
                    Ok(Got::Found(body)) => came(index, Ok(Some(body))),
                    Ok(Got::Missing | Got::Expired) => came(index, Ok(None)),
                    Err(error) if error.stops_all() => return Err(error),
                    Err(error) => came(index, Err(error)),
                }
            }
            again.into_iter().rev().for_each(|item| waiting.push_front(item));
            self.wait(wait);
        }
        Ok(())
    }

    /// What Graph answers each of `items`, asked in one batch, the gate told how Outlook took them.
    fn ask_batch(&self, items: &[&Item]) -> Result<Answers, ServerError> {
        let mut request = Request::post(format!("{ROOT}/$batch"))
            .header("Accept", "application/json")
            .header("Prefer", IMMUTABLE_IDS)
            .body("application/json", batch::write(items));
        let Exchanged { response, verdict, sent, token } = self.repeat(&mut request, items.len())?;
        let Got::Found(body) = self.settle(verdict, response.body, &mut false)? else {
            return Err(ServerError::Garbled("Outlook found nothing to ask a batch of requests of.".to_owned()));
        };
        let answers = batch::read(&body, items.len())?;
        let retry_after = answers.iter().filter_map(|answer| answer.retry_after).max();
        let each: Vec<(Verdict, Vec<u8>)> = answers
            .into_iter()
            .map(|answer| match judge(&answer) {
                // In a batch, which is Graph's own, an answer without a word is Graph's too.
                Verdict::Unread(_) => (Verdict::Failed(answer.status), answer.body),
                verdict => (verdict, answer.body),
            })
            .collect();
        let throttled = each.iter().filter(|(verdict, _)| *verdict == Verdict::Throttled).count();
        let all_throttled = throttled == each.len();
        if !all_throttled {
            self.gate.taken(sent);
        }
        if throttled > 0 {
            self.gate.throttled(sent, retry_after);
        }
        let renewed = self.is_outgrown(&token, each.iter().map(|(verdict, _)| verdict));
        Ok(Answers { each, all_throttled, renewed })
    }

    /// What Graph answers `request`, which does no more asked twice than asked once.
    fn send(&self, mut request: Request) -> Result<Got<Vec<u8>>, ServerError> {
        let Exchanged { response, verdict, sent, .. } = self.repeat(&mut request, 1)?;
        if verdict != Verdict::Throttled {
            self.gate.taken(sent);
        }
        self.settle(verdict, response.body, &mut false)
    }

    /// `request`, which does no more asked twice than asked once, asked through `places` of the gate
    /// until it is answered, or was asked often enough ([`Tries`]).
    fn repeat(&self, request: &mut Request, places: usize) -> Result<Exchanged, ServerError> {
        let mut tries = Tries::default();
        loop {
            let exchanged = self.exchange(request, places).map_err(asked_again)?;
            match tries.again(&exchanged.verdict) {
                Some(wait) => self.wait(wait),
                None => return Ok(exchanged),
            }
        }
    }

    /// `request` asked with the account's access token; once more with a new one when Graph turned
    /// the token down in a way a new one may not be: it did nothing with it.
    fn exchange(&self, request: &mut Request, places: usize) -> Result<Exchanged, SendError> {
        let exchanged = self.exchange_once(request, places)?;
        if self.is_outgrown(&exchanged.token, [&exchanged.verdict]) {
            return self.exchange_once(request, places);
        }
        Ok(exchanged)
    }

    /// `request` asked once, through `places` of the gate, which is told if Graph turned it away for
    /// too many at once.
    fn exchange_once(&self, request: &mut Request, places: usize) -> Result<Exchanged, SendError> {
        let place = self.gate.enter(places, self.priority).map_err(SendError::TurnedBack)?;
        // Asked for once the request goes, so that it lasts until it arrives however long that took.
        let token = self.tokens.token().map_err(SendError::TurnedBack)?;
        request.headers.retain(|(name, _)| *name != AUTHORIZATION);
        request.headers.push((AUTHORIZATION, bearer(&token)));
        let response = self.http.send(request).map_err(|error| web::unanswered(OUTLOOK, request, error))?;
        let response = web::answered(OUTLOOK, response)?;
        let verdict = judge(&response);
        if verdict == Verdict::Throttled {
            self.gate.throttled(place.sent(), response.retry_after);
        }
        Ok(Exchanged { response, verdict, sent: place.sent(), token })
    }

    /// Whether what came of requests that carried `token`, `verdicts`, turned it down in a way a new
    /// one may not be, `token` being let go: as no longer good (it ran out early, or was taken back),
    /// or as not allowing what was asked when the person has signed in again since, perhaps allowing
    /// it.
    fn is_outgrown<'v>(&self, token: &Secret, verdicts: impl IntoIterator<Item = &'v Verdict>) -> bool {
        let (mut refused, mut denied) = (false, false);
        for verdict in verdicts {
            refused |= *verdict == Verdict::TokenRefused;
            denied |= matches!(verdict, Verdict::Denied(_));
        }
        if refused {
            self.tokens.rejected(token);
        }
        refused || denied && self.tokens.renewed_since(token)
    }

    /// What `verdict`, the last on a request, and `body`, what it was answered, come to. One Graph
    /// denied or kept failing at fails alone where the account `stands`, which is asked for once.
    fn settle(&self, verdict: Verdict, body: Vec<u8>, stands: &mut bool) -> Result<Got<Vec<u8>>, ServerError> {
        if !*stands && matches!(verdict, Verdict::Denied(_) | Verdict::Failed(_) | Verdict::InTheWay(_)) {
            self.stands()?;
            *stands = true;
        }
        Err(match verdict {
            Verdict::Done => return Ok(Got::Found(body)),
            Verdict::Missing => return Ok(Got::Missing),
            Verdict::Expired => return Ok(Got::Expired),
            Verdict::TokenRefused => turned_out(),
            Verdict::Throttled => slow_down(),
            Verdict::Denied(why) | Verdict::Refused(why) => ServerError::Refused(why),
            Verdict::Failed(status) => {
                ServerError::Garbled(format!("Outlook failed at it, and only at it ({status})."))
            }
            Verdict::InTheWay(why) => ServerError::Garbled(why),
            Verdict::Unread(why) | Verdict::Unserved(why) => ServerError::Unavailable(why),
        })
    }

    /// Asks for the Inbox, which every account has: whether Outlook serves the account at all, for
    /// what it denied or failed at to be about that alone. If not, why.
    fn stands(&self) -> Result<(), ServerError> {
        let at = format!("{ROOT}/me/mailFolders/inbox{}", query(&[("$select", "id")]));
        let mut request = Request::get(at).header("Accept", "application/json").header("Prefer", IMMUTABLE_IDS);
        let exchanged = self.repeat(&mut request, 1)?;
        if exchanged.verdict != Verdict::Throttled {
            self.gate.taken(exchanged.sent);
        }
        serves(exchanged.verdict)
    }
}

/// What Graph answered the requests of a batch.
struct Answers {
    /// What became of each, and what it was told, in the order asked.
    each: Vec<(Verdict, Vec<u8>)>,
    /// Outlook turned every one away for too many at once.
    all_throttled: bool,
    /// The access token they carried was let go: those it was turned down for may do with a new one.
    renewed: bool,
}

/// What `verdict`, on a request for what every account has, says of the account: that Outlook serves
/// it, or why not.
fn serves(verdict: Verdict) -> Result<(), ServerError> {
    Err(match verdict {
        Verdict::Done => return Ok(()),
        // The person, or their organization, didn't allow Ore all it asked for as they signed in.
        Verdict::Denied(_) => ServerError::SignInRefused(
            "Microsoft didn’t let Ore read and organize this account’s mail: sign in again, and allow it.".to_owned(),
        ),
        Verdict::TokenRefused => turned_out(),
        Verdict::Throttled => slow_down(),
        Verdict::Failed(status) => not_answering(status),
        Verdict::InTheWay(why) | Verdict::Unread(why) | Verdict::Unserved(why) => ServerError::Unavailable(why),
        Verdict::Refused(why) => ServerError::Refused(why),
        Verdict::Missing | Verdict::Expired => {
            ServerError::Garbled("Outlook has no Inbox for this account.".to_owned())
        }
    })
}

fn turned_out() -> ServerError {
    ServerError::SignInRefused("Microsoft no longer lets Ore reach this account’s mail.".to_owned())
}

fn slow_down() -> ServerError {
    ServerError::RateLimited("Outlook asked Ore to slow down for a while.".to_owned())
}

fn not_answering(status: u16) -> ServerError {
    ServerError::Unavailable(format!("Outlook isn’t answering right now ({status})."))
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
        .header(AUTHORIZATION, bearer(access));
    let answered = http.send(&request).map_err(|error| web::unanswered(OUTLOOK, &request, error));
    let response = answered.and_then(|response| web::answered(OUTLOOK, response)).map_err(asked_again)?;
    serves(judge(&response))?;
    let me: Me = read(&response.body)?;
    let address = |name: Option<String>| name.map(|name| name.trim().to_owned()).filter(|name| name.contains('@'));
    Ok(Identity {
        email: address(me.mail).or_else(|| address(me.user_principal_name)),
        name: me.display_name.map(|name| name.trim().to_owned()).filter(|name| !name.is_empty()),
    })
}

/// `value` inside an OData string literal: a quote written twice.
pub(super) fn literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// `body`, JSON Graph answered, read as `T`. Exchange counts text in UTF-16, and what it cuts short, as
/// each message's preview, may end in half an emoji: that half is read as a character lost.
pub(super) fn read<T: DeserializeOwned>(body: &[u8]) -> Result<T, ServerError> {
    web::read(OUTLOOK, body).or_else(|error| web::read(OUTLOOK, &mended(body).ok_or(error)?))
}

/// `body`, JSON, with each half of a UTF-16 pair escaped without its other half made U+FFFD, which no
/// string of Rust's holds: none where every one has it.
fn mended(body: &[u8]) -> Option<Vec<u8>> {
    let unit = |at: usize| {
        let digits = body.get(at..at + 6)?.strip_prefix(b"\\u")?;
        u16::from_str_radix(str::from_utf8(digits).ok()?, 16).ok()
    };
    let mut mended = Vec::with_capacity(body.len());
    let (mut at, mut is_mended) = (0, false);
    while let Some(&byte) = body.get(at) {
        let taken = match (byte, unit(at)) {
            (b'\\', Some(0xD800..=0xDBFF)) if matches!(unit(at + 6), Some(0xDC00..=0xDFFF)) => 12,
            (b'\\', Some(0xD800..=0xDFFF)) => {
                mended.extend(b"\\ufffd");
                (at, is_mended) = (at + 6, true);
                continue;
            }
            // What it escapes goes with it: a backslash itself starts nothing.
            (b'\\', _) => 2,
            _ => 1,
        };
        mended.extend(body.get(at..at + taken).unwrap_or(&body[at..]));
        at += taken;
    }
    is_mended.then_some(mended)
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

/// Whether `at` is a link Graph handed out, not a path under its root.
fn is_link(at: &str) -> bool {
    !at.starts_with('/')
}

#[cfg(test)]
mod tests;
