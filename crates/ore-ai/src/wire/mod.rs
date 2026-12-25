//! The requests each provider takes, and its answers read back. Nothing here sends: the app sends
//! each [`Call`] on a worker and hands back what came, a model's answer as it comes
//! ([`Listening`]).

mod chat;
mod gemini;
mod messages;
mod stream;

pub use stream::Listening;

use std::fmt;

use ore_core::Secret;
use serde_json::Value;

use crate::provider::Dialect;
use crate::{Endpoint, Failure, Prompt, Provider, Ready};

/// What a request asks of what it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

/// One request to a provider, to send as it is.
#[derive(Clone, PartialEq, Eq)]
pub struct Call {
    pub method: Method,
    pub url: String,
    /// Its headers, the key among them.
    pub headers: Vec<(&'static str, String)>,
    /// What it sends; empty for none.
    pub body: Vec<u8>,
}

/// The most characters of what a provider said that a failure repeats.
const MOST_SAID: usize = 300;

/// The models no assistant writes with, by a word in their names: those that embed, draw, speak,
/// hear or moderate.
const NOT_WRITERS: [&str; 12] = [
    "embed",
    "tts",
    "whisper",
    "transcribe",
    "dall-e",
    "image",
    "moderation",
    "realtime",
    "audio",
    "sora",
    "babbage",
    "davinci",
];

/// OpenAI's models that its Chat Completions doesn't take, by a word in their names: those that think at
/// length or write code answer only through its Responses, and those that talk live through its Live.
const NOT_IN_CHAT: [&str; 5] = ["-pro", "codex", "deep-research", "gpt-live", "instruct"];

/// The request asking the model `ready` names for `prompt`, with `key` where the provider needs
/// one. Its answer comes as the model writes it, for a [`Listening`] to read.
pub fn ask(ready: &Ready, key: Option<&Secret>, prompt: &Prompt) -> Call {
    let (url, body) = match ready.provider.dialect() {
        Dialect::Chat => chat::ask(&ready.endpoint, &ready.model, prompt),
        Dialect::Gemini => gemini::ask(&ready.endpoint, &ready.model, prompt),
        Dialect::Messages => messages::ask(&ready.endpoint, &ready.model, prompt),
    };
    let mut headers = authorization(ready.provider, key);
    headers.push(("Content-Type", "application/json".to_owned()));
    Call { method: Method::Post, url, headers, body: body.to_string().into_bytes() }
}

/// The text `provider` answered with `status` and `body`, an answer that came whole; or why there
/// is none to use.
pub fn answer(provider: Provider, status: u16, body: &[u8]) -> Result<String, Failure> {
    let value = read(status, body)?;
    let text = match provider.dialect() {
        Dialect::Chat => chat::answer(&value),
        Dialect::Gemini => gemini::answer(&value),
        Dialect::Messages => messages::answer(&value),
    }?;
    if is_cut_short(provider, &value) {
        return Err(Failure::CutShort(text.trim().to_owned()));
    }
    let text = text.trim();
    if text.is_empty() { Err(Failure::Empty) } else { Ok(text.to_owned()) }
}

/// Whether `value`, an answer of `provider`'s or an event of one coming, says the model stopped for want
/// of room, not because it had finished.
fn is_cut_short(provider: Provider, value: &Value) -> bool {
    match provider.dialect() {
        Dialect::Chat => chat::is_cut_short(value),
        Dialect::Gemini => gemini::is_cut_short(value),
        Dialect::Messages => messages::is_cut_short(value),
    }
}

/// The request listing the models `provider` offers at `endpoint`.
pub fn list_models(provider: Provider, endpoint: &Endpoint, key: Option<&Secret>) -> Call {
    let url = match provider.dialect() {
        Dialect::Chat => endpoint.join("models"),
        Dialect::Gemini => endpoint.join("models?pageSize=1000"),
        Dialect::Messages => endpoint.join("models?limit=1000"),
    };
    Call { method: Method::Get, url, headers: authorization(provider, key), body: Vec::new() }
}

/// The models `provider` listed with `status` and `body`, newest first where it says which are,
/// those that don't write left out.
pub fn models(provider: Provider, status: u16, body: &[u8]) -> Result<Vec<String>, Failure> {
    let value = read(status, body)?;
    let mut listed = match provider.dialect() {
        Dialect::Chat | Dialect::Messages => chat::models(&value),
        Dialect::Gemini => gemini::models(&value),
    }
    .ok_or(Failure::Garbled)?;
    // Newest first where the provider dates them; the sort is stable, so in its order otherwise.
    listed.sort_by_key(|model| std::cmp::Reverse(model.created));
    let not_in_chat: &[&str] = if provider == Provider::OpenAi { &NOT_IN_CHAT } else { &[] };
    let mut names: Vec<String> = Vec::with_capacity(listed.len());
    for model in listed {
        let lower = model.id.to_ascii_lowercase();
        let writes = !NOT_WRITERS.iter().chain(not_in_chat).any(|word| lower.contains(word));
        if !model.id.is_empty() && writes && !names.contains(&model.id) {
            names.push(model.id);
        }
    }
    Ok(names)
}

/// A model a provider listed.
struct Listed {
    id: String,
    /// When it was made, in seconds since 1970, where the provider says.
    created: Option<i64>,
}

/// The headers that carry `key` to `provider`, and the version of its API Ore speaks.
fn authorization(provider: Provider, key: Option<&Secret>) -> Vec<(&'static str, String)> {
    let key = key.map(Secret::expose).filter(|key| !key.trim().is_empty()).map(str::trim);
    match (provider.dialect(), key) {
        (Dialect::Chat, Some(key)) => vec![("Authorization", format!("Bearer {key}"))],
        (Dialect::Chat, None) => Vec::new(),
        (Dialect::Gemini, key) => key.map(|key| vec![("x-goog-api-key", key.to_owned())]).unwrap_or_default(),
        (Dialect::Messages, key) => {
            let mut headers = vec![("anthropic-version", messages::VERSION.to_owned())];
            headers.extend(key.map(|key| ("x-api-key", key.to_owned())));
            headers
        }
    }
}

/// The JSON a provider answered, when it did what was asked; else why not, from what it said.
fn read(status: u16, body: &[u8]) -> Result<Value, Failure> {
    let value: Option<Value> = serde_json::from_slice(body).ok();
    if (200..300).contains(&status) {
        return value.ok_or(Failure::Garbled);
    }
    Err(refusal(status, value.as_ref()))
}

/// Why a provider refused with `status`, from what it said in `value`.
fn refusal(status: u16, value: Option<&Value>) -> Failure {
    let said = value.map(said).unwrap_or_default();
    let code = value.map(code).unwrap_or_default();
    let lower = said.to_ascii_lowercase();
    let too_long = code == "context_length_exceeded"
        || ["context length", "context window", "too long", "maximum number of tokens", "too many tokens"]
            .iter()
            .any(|hint| lower.contains(hint));
    match status {
        401 | 403 => Failure::KeyRefused(said),
        // Gemini answers a key it doesn't know with 400, and says so.
        400 if code == "API_KEY_INVALID" => Failure::KeyRefused(said),
        402 | 429 => Failure::Limited(said),
        404 => Failure::NoModel(said),
        413 => Failure::TooLong(said),
        400 | 422 if too_long => Failure::TooLong(said),
        500..=599 => Failure::Busy(said),
        _ => Failure::Refused(said),
    }
}

/// Why an answer broke off as it came, from what the provider said in `value`: by then its status
/// said all was well, so the kind of error it names tells them apart.
fn interrupted(value: &Value) -> Failure {
    let said = said(value);
    let error = &value["error"];
    let kind = [&error["type"], &error["status"], &error["code"]]
        .into_iter()
        .find_map(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let is = |hints: &[&str]| hints.iter().any(|hint| kind.contains(hint));
    if is(&["overloaded", "unavailable", "server_error", "api_error", "internal", "timeout"]) {
        Failure::Busy(said)
    } else if is(&["rate_limit", "quota", "exhausted", "billing"]) {
        Failure::Limited(said)
    } else if is(&["authentication", "permission", "unauthenticated", "invalid_api_key"]) {
        Failure::KeyRefused(said)
    } else {
        Failure::Refused(said)
    }
}

/// What a provider said in its refusal, cut to [`MOST_SAID`] characters: `error.message`, or the
/// `error`, `message` or `detail` some compatible servers give instead.
fn said(value: &Value) -> String {
    let error = &value["error"];
    let said = [&error["message"], error, &value["message"], &value["detail"]]
        .into_iter()
        .find_map(Value::as_str)
        .unwrap_or_default();
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    if said.chars().count() <= MOST_SAID {
        return said;
    }
    let cut: String = said.chars().take(MOST_SAID).collect();
    format!("{}…", cut.trim_end())
}

/// What kind of refusal a provider said it was: OpenAI's `code`, or the reason in Gemini's
/// details.
fn code(value: &Value) -> String {
    let error = &value["error"];
    let reason =
        error["details"].as_array().and_then(|details| details.iter().find_map(|detail| detail["reason"].as_str()));
    reason.or_else(|| error["code"].as_str()).unwrap_or_default().to_owned()
}

impl fmt::Debug for Call {
    /// Names its headers but never says what they hold: one is the key.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let headers: Vec<&str> = self.headers.iter().map(|(name, _)| *name).collect();
        f.debug_struct("Call")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("headers", &headers)
            .field("body", &format_args!("{} bytes", self.body.len()))
            .finish()
    }
}

#[cfg(test)]
mod tests;
