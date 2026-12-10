//! Google's Gemini API.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};

use super::Listed;
use crate::{Endpoint, Failure, Prompt};

/// What a model's name keeps as it is in an address: the rest is escaped.
const IN_NAME: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// Why a candidate ends that means the model wouldn't answer, rather than that it finished.
const DECLINED: [&str; 6] = ["SAFETY", "RECITATION", "BLOCKLIST", "PROHIBITED_CONTENT", "SPII", "IMAGE_SAFETY"];

/// Where to ask and what to send.
pub(super) fn ask(endpoint: &Endpoint, model: &str, prompt: &Prompt) -> (String, Value) {
    let body = json!({
        "systemInstruction": { "parts": [{ "text": prompt.system }] },
        "contents": [{ "role": "user", "parts": [{ "text": prompt.user }] }],
    });
    let model = utf8_percent_encode(bare(model), IN_NAME);
    (endpoint.join(&format!("models/{model}:generateContent")), body)
}

/// The text of the first candidate's parts, its thoughts left out.
pub(super) fn answer(value: &Value) -> Result<String, Failure> {
    if value["promptFeedback"]["blockReason"].is_string() {
        return Err(Failure::Declined);
    }
    let candidate = &value["candidates"][0];
    let text: String = candidate["content"]["parts"]
        .as_array()
        .map(|parts| {
            parts.iter().filter(|part| part["thought"] != true).filter_map(|part| part["text"].as_str()).collect()
        })
        .unwrap_or_default();
    let declined = candidate["finishReason"].as_str().is_some_and(|reason| DECLINED.contains(&reason));
    match (text.trim().is_empty(), declined, candidate.is_object()) {
        (true, true, _) => Err(Failure::Declined),
        (true, false, false) => Err(Failure::Garbled),
        _ => Ok(text),
    }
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
