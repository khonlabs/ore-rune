//! OpenAI's Chat Completions, which OpenAI-compatible servers speak too.

use serde_json::{Value, json};

use super::Listed;
use crate::{Endpoint, Failure, Prompt};

/// Where to ask and what to send.
pub(super) fn ask(endpoint: &Endpoint, model: &str, prompt: &Prompt) -> (String, Value) {
    let body = json!({
        "model": model,
        "messages": [
            { "role": "system", "content": prompt.system },
            { "role": "user", "content": prompt.user },
        ],
    });
    (endpoint.join("chat/completions"), body)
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
