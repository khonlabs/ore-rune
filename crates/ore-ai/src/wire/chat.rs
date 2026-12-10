//! OpenAI's Chat Completions, which OpenAI-compatible servers speak too.

use serde_json::{Value, json};

use super::stream::Heard;
use super::{Listed, interrupted};
use crate::{Endpoint, Failure, Prompt, Speaker};

/// Where to ask and what to send: the answer comes as it is written.
pub(super) fn ask(endpoint: &Endpoint, model: &str, prompt: &Prompt) -> (String, Value) {
    let mut messages = vec![json!({ "role": "system", "content": prompt.system })];
    messages.extend(prompt.turns.iter().map(|turn| {
        let role = match turn.speaker {
            Speaker::Person => "user",
            Speaker::Model => "assistant",
        };
        json!({ "role": role, "content": turn.text })
    }));
    let body = json!({ "model": model, "messages": messages, "stream": true });
    (endpoint.join("chat/completions"), body)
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
