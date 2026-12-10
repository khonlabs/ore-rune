//! Anthropic's Messages API.

use serde_json::{Value, json};

use crate::{Endpoint, Failure, Prompt};

/// The version of the API Ore speaks, which every request names.
pub(super) const VERSION: &str = "2023-06-01";

/// The most tokens an answer may run to, which the API needs said: a long message's worth, and
/// more than a summary takes.
const MOST_TOKENS: u32 = 4096;

/// Where to ask and what to send.
pub(super) fn ask(endpoint: &Endpoint, model: &str, prompt: &Prompt) -> (String, Value) {
    let body = json!({
        "model": model,
        "max_tokens": MOST_TOKENS,
        "system": prompt.system,
        "messages": [{ "role": "user", "content": prompt.user }],
    });
    (endpoint.join("messages"), body)
}

/// The text the answer's text blocks hold, run together.
pub(super) fn answer(value: &Value) -> Result<String, Failure> {
    if value["stop_reason"] == "refusal" {
        return Err(Failure::Declined);
    }
    let blocks = value["content"].as_array().ok_or(Failure::Garbled)?;
    Ok(blocks.iter().filter(|block| block["type"] == "text").filter_map(|block| block["text"].as_str()).collect())
}
