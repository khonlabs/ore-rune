//! Anthropic's Messages API.

use serde_json::{Value, json};

use super::interrupted;
use super::stream::Heard;
use crate::{Endpoint, Failure, Prompt, Speaker, Turn};

/// The version of the API Ore speaks, which every request names.
pub(super) const VERSION: &str = "2023-06-01";

/// The most tokens an answer may run to, which the API needs said: room for a long message and
/// for the thinking a model does before it, well inside what every current model writes at once.
const MOST_TOKENS: u32 = 16_000;

/// Where to ask and what to send: the answer comes as it is written.
pub(super) fn ask(endpoint: &Endpoint, model: &str, prompt: &Prompt) -> (String, Value) {
    let messages: Vec<Value> = prompt
        .turns
        .iter()
        .map(|turn| {
            let role = match turn.speaker {
                Speaker::Person => "user",
                Speaker::Model => "assistant",
            };
            json!({ "role": role, "content": content(turn) })
        })
        .collect();
    let body = json!({
        "model": model,
        "max_tokens": MOST_TOKENS,
        "system": prompt.system,
        "messages": messages,
        "stream": true,
    });
    (endpoint.join("messages"), body)
}

/// What `turn` says: its words alone, or, where it brings files, each of them in a block ahead
/// of its words, a picture as an image and a PDF as a document.
fn content(turn: &Turn) -> Value {
    if turn.files.is_empty() {
        return Value::from(turn.text.as_str());
    }
    let mut blocks: Vec<Value> = turn
        .files
        .iter()
        .map(|file| {
            let kind = if file.format.is_picture() { "image" } else { "document" };
            let source =
                json!({ "type": "base64", "media_type": file.format.media_type(), "data": file.data.base64() });
            json!({ "type": kind, "source": source })
        })
        .collect();
    blocks.push(json!({ "type": "text", "text": turn.text }));
    Value::Array(blocks)
}

/// Whether `value`, an answer or an event of one coming, says the model stopped for want of room: in
/// the answer, or in all it reads and writes at once.
pub(super) fn is_cut_short(value: &Value) -> bool {
    [&value["stop_reason"], &value["delta"]["stop_reason"]]
        .into_iter()
        .any(|reason| reason == "max_tokens" || reason == "model_context_window_exceeded")
}

/// The text the answer's text blocks hold, run together.
pub(super) fn answer(value: &Value) -> Result<String, Failure> {
    if value["stop_reason"] == "refusal" {
        return Err(Failure::Declined);
    }
    let blocks = value["content"].as_array().ok_or(Failure::Garbled)?;
    Ok(blocks.iter().filter(|block| block["type"] == "text").filter_map(|block| block["text"].as_str()).collect())
}

/// What one event of an answer coming says: the text a text block adds, its thinking left out.
pub(super) fn heard(value: &Value) -> Heard {
    match value["type"].as_str() {
        Some("content_block_delta") if value["delta"]["type"] == "text_delta" => {
            match value["delta"]["text"].as_str() {
                Some(text) if !text.is_empty() => Heard::Text(text.to_owned()),
                _ => Heard::Nothing,
            }
        }
        Some("message_delta") if value["delta"]["stop_reason"] == "refusal" => Heard::Declined,
        Some("error") => Heard::Failed(interrupted(value)),
        _ => Heard::Nothing,
    }
}
