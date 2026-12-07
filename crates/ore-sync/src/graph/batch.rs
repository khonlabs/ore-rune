//! Many requests to Graph in one: a JSON batch (`$batch`), which names each request by an id and
//! is answered with one answer for each, in whatever order Graph got to them. Graph takes [`MOST`]
//! at a time. Each request asks for ids that outlive moves, as every request on its own does.

use ore_core::ServerError;
use ore_net::Method;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::api::IMMUTABLE_IDS;

/// The most requests one batch holds.
pub(super) const MOST: usize = 20;

/// One request of a batch: what it asks of `path`, under Graph's root and with its query, sending
/// `body` when it has one.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Item {
    pub method: Method,
    pub path: String,
    pub body: Option<Value>,
}

impl Item {
    pub fn get(path: String) -> Self {
        Self { method: Method::Get, path, body: None }
    }

    pub fn patch(path: String, body: Value) -> Self {
        Self { method: Method::Patch, path, body: Some(body) }
    }

    pub fn post(path: String, body: Value) -> Self {
        Self { method: Method::Post, path, body: Some(body) }
    }

    /// A request to do what `path` names, sending nothing with it.
    pub fn post_empty(path: String) -> Self {
        Self { method: Method::Post, path, body: None }
    }
}

/// What one request of a batch was answered: its status, and what it said, as JSON; empty for an
/// answer with nothing in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

/// The body of the batch asking for `items`, each named by where it is among them.
pub(super) fn write(items: &[&Item]) -> Vec<u8> {
    let requests: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let mut headers = Map::new();
            headers.insert("Prefer".to_owned(), json!(IMMUTABLE_IDS));
            let mut request = json!({ "id": index.to_string(), "method": method(item.method), "url": item.path });
            // Graph refuses a request in a batch that could send something and sends nothing,
            // even one that takes nothing (`permanentDelete`): it sends an empty object.
            let body = match (&item.body, item.method) {
                (Some(body), _) => Some(body.clone()),
                (None, Method::Post | Method::Put | Method::Patch) => Some(json!({})),
                (None, Method::Get | Method::Delete) => None,
            };
            if let Some(body) = body {
                headers.insert("Content-Type".to_owned(), json!("application/json"));
                request["body"] = body;
            }
            request["headers"] = Value::Object(headers);
            request
        })
        .collect();
    json!({ "requests": requests }).to_string().into_bytes()
}

/// The answer to each of the `count` requests of a batch, by where it was among them, from
/// `body`. A batch missing an answer, or one Ore can't read, is garbled.
pub(super) fn read(body: &[u8], count: usize) -> Result<Vec<Answer>, ServerError> {
    #[derive(Deserialize)]
    struct Batch {
        responses: Vec<Answered>,
    }
    #[derive(Deserialize)]
    struct Answered {
        id: String,
        status: u16,
        #[serde(default)]
        body: Option<Value>,
    }
    let batch: Batch = serde_json::from_slice(body).map_err(|_| garbled())?;
    let mut answers: Vec<Option<Answer>> = vec![None; count];
    for answered in batch.responses {
        let slot = answered.id.parse::<usize>().ok().and_then(|index| answers.get_mut(index)).ok_or_else(garbled)?;
        let body = answered.body.map(|body| body.to_string().into_bytes()).unwrap_or_default();
        *slot = Some(Answer { status: answered.status, body });
    }
    answers.into_iter().collect::<Option<Vec<_>>>().ok_or_else(garbled)
}

fn method(method: Method) -> &'static str {
    match method {
        Method::Get => "GET",
        Method::Post => "POST",
        Method::Put => "PUT",
        Method::Patch => "PATCH",
        Method::Delete => "DELETE",
    }
}

fn garbled() -> ServerError {
    ServerError::Garbled("Outlook answered a batch of requests in a way Ore couldn’t read.".to_owned())
}

#[cfg(test)]
mod tests;
