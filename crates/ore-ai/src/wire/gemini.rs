//! Google's Gemini API.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};

use super::stream::Heard;
use super::{Listed, interrupted};
use crate::{Endpoint, Failure, Prompt, Speaker};

/// What a model's name keeps as it is in an address: the rest is escaped.
const IN_NAME: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// Why a candidate ends that means the model wouldn't answer, rather than that it finished.
const DECLINED: [&str; 6] = ["SAFETY", "RECITATION", "BLOCKLIST", "PROHIBITED_CONTENT", "SPII", "IMAGE_SAFETY"];

/// Where to ask and what to send: the answer comes as it is written.
pub(super) fn ask(endpoint: &Endpoint, model: &str, prompt: &Prompt) -> (String, Value) {
    let contents: Vec<Value> = prompt
        .turns
        .iter()
        .map(|turn| {
            let role = match turn.speaker {
                Speaker::Person => "user",
                Speaker::Model => "model",
            };
            // The files a turn brings come ahead of its words.
            let mut parts: Vec<Value> = turn
                .files
                .iter()
                .map(|file| {
                    json!({ "inlineData": { "mimeType": file.format.media_type(), "data": file.data.base64() } })
                })
                .collect();
            parts.push(json!({ "text": turn.text }));
            json!({ "role": role, "parts": parts })
        })
        .collect();
    let body = json!({
        "systemInstruction": { "parts": [{ "text": prompt.system }] },
        "contents": contents,
    });
    let model = utf8_percent_encode(bare(model), IN_NAME);
    (endpoint.join(&format!("models/{model}:streamGenerateContent?alt=sse")), body)
}

/// Whether `value`, an answer or an event of one coming, says the model stopped for want of room.
pub(super) fn is_cut_short(value: &Value) -> bool {
    value["candidates"][0]["finishReason"] == "MAX_TOKENS"
}

/// The text of the first candidate's parts, its thoughts left out.
pub(super) fn answer(value: &Value) -> Result<String, Failure> {
    if value["promptFeedback"]["blockReason"].is_string() {
        return Err(Failure::Declined);
    }
    let candidate = &value["candidates"][0];
    let text = said(candidate);
    match (text.trim().is_empty(), declined(candidate), candidate.is_object()) {
        (true, true, _) => Err(Failure::Declined),
        (true, false, false) => Err(Failure::Garbled),
        _ => Ok(text),
    }
}

/// What one event of an answer coming says: the text the first candidate adds. A candidate that
/// ends declined counts only when it wrote nothing, as in an answer that comes whole.
pub(super) fn heard(value: &Value) -> Heard {
    if value["error"].is_object() {
        return Heard::Failed(interrupted(value));
    }
    if value["promptFeedback"]["blockReason"].is_string() {
        return Heard::Declined;
    }
    let candidate = &value["candidates"][0];
    let text = said(candidate);
    match (text.is_empty(), declined(candidate)) {
        (false, _) => Heard::Text(text),
        (true, true) => Heard::Unwritten,
        (true, false) => Heard::Nothing,
    }
}

/// The text of `candidate`'s parts, its thoughts left out.
fn said(candidate: &Value) -> String {
    candidate["content"]["parts"]
        .as_array()
        .map(|parts| {
            parts.iter().filter(|part| part["thought"] != true).filter_map(|part| part["text"].as_str()).collect()
        })
        .unwrap_or_default()
}

/// Whether `candidate` ended because the model wouldn't answer.
fn declined(candidate: &Value) -> bool {
    candidate["finishReason"].as_str().is_some_and(|reason| DECLINED.contains(&reason))
}

/// The models a listing names that write text, without the `models/` their names start with.
pub(super) fn models(value: &Value) -> Option<Vec<Listed>> {
    let Some(listed) = value["models"].as_array() else {
        // A key with no models to list answers with none at all.
        return value.as_object().filter(|object| object.is_empty()).map(|_| Vec::new());
    };
    Some(
        listed
            .iter()
            .filter(|model| {
                model["supportedGenerationMethods"]
                    .as_array()
                    .is_some_and(|methods| methods.iter().any(|method| method == "generateContent"))
            })
            .filter_map(|model| Some(Listed { id: bare(model["name"].as_str()?).to_owned(), created: None }))
            .collect(),
    )
}

/// A model's name without the `models/` the API puts ahead of it.
fn bare(model: &str) -> &str {
    let model = model.trim();
    model.strip_prefix("models/").unwrap_or(model)
}
