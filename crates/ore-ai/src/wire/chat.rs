//! OpenAI's Chat Completions, which OpenAI-compatible servers speak too.

use serde_json::{Value, json};

use super::stream::Heard;
use super::{Listed, interrupted};
use crate::{Endpoint, Failure, Prompt, Speaker, Turn};

/// Where to ask and what to send: the answer comes as it is written.
pub(super) fn ask(endpoint: &Endpoint, model: &str, prompt: &Prompt) -> (String, Value) {
    let mut messages = vec![json!({ "role": "system", "content": prompt.system })];
    messages.extend(prompt.turns.iter().map(|turn| {
        let role = match turn.speaker {
            Speaker::Person => "user",
            Speaker::Model => "assistant",
        };
        json!({ "role": role, "content": content(turn) })
    }));
    let body = json!({ "model": model, "messages": messages, "stream": true });
    (endpoint.join("chat/completions"), body)
}

/// What `turn` says: its words alone, as every server takes them, or, where it brings files,
/// each of them ahead of its words, a picture as an image and a document as a file, both written
/// out as `data:` addresses.
fn content(turn: &Turn) -> Value {
    if turn.files.is_empty() {
        return Value::from(turn.text.as_str());
    }
    let mut parts: Vec<Value> = turn
        .files
        .iter()
        .map(|file| {
            let data = format!("data:{};base64,{}", file.format.media_type(), file.data.base64());
            if file.format.is_picture() {
                json!({ "type": "image_url", "image_url": { "url": data } })
            } else {
                json!({ "type": "file", "file": { "filename": file.name, "file_data": data } })
            }
        })
        .collect();
    parts.push(json!({ "type": "text", "text": turn.text }));
    Value::Array(parts)
}

/// What one event of an answer coming says: the text the first choice adds.
pub(super) fn heard(value: &Value) -> Heard {
    if value["error"].is_object() || value["error"].is_string() {
        return Heard::Failed(interrupted(value));
    }
    let choice = &value["choices"][0];
    let delta = &choice["delta"];
    if delta["refusal"].as_str().is_some_and(|refusal| !refusal.trim().is_empty())
        || choice["finish_reason"] == "content_filter"
    {
        return Heard::Declined;
    }
    match delta["content"].as_str() {
        Some(text) if !text.is_empty() => Heard::Text(text.to_owned()),
        _ => Heard::Nothing,
    }
}

/// Whether `value`, an answer or an event of one coming, says the model stopped for want of room.
pub(super) fn is_cut_short(value: &Value) -> bool {
    value["choices"][0]["finish_reason"] == "length"
}

/// The text of the first choice.
pub(super) fn answer(value: &Value) -> Result<String, Failure> {
    let choice = &value["choices"][0];
    let message = &choice["message"];
    if message["refusal"].as_str().is_some_and(|refusal| !refusal.trim().is_empty())
        || choice["finish_reason"] == "content_filter"
    {
        return Err(Failure::Declined);
    }
    match &message["content"] {
        Value::String(text) => Ok(text.clone()),
        // Some servers answer in parts, as requests may ask.
        Value::Array(parts) => Ok(parts.iter().filter_map(|part| part["text"].as_str()).collect()),
        Value::Null if choice.is_object() => Err(Failure::Empty),
        _ => Err(Failure::Garbled),
    }
}

/// The models a `/models` listing names: OpenAI's, a compatible server's, and Anthropic's, which
/// is shaped the same.
pub(super) fn models(value: &Value) -> Option<Vec<Listed>> {
    let data = value["data"].as_array()?;
    Some(
        data.iter()
            .filter_map(|model| {
                let id = model["id"].as_str()?.trim().to_owned();
                Some(Listed { id, created: model["created"].as_i64() })
            })
            .collect(),
    )
}
