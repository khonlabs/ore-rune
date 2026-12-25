//! (Tests only.) What requests to the Outlook in memory meet instead of their answers, or beside
//! them: a refusal, a page of a proxy's, a connection that breaks off; for every request, or those
//! for one thing; for good, or a number of times.

use ore_net::{FetchError, Method, Request, Response};
use serde_json::json;
use std::time::Duration;

use super::JSON;

/// What requests meet instead of their answers. Made as one that every request meets for good.
#[derive(Clone, Debug)]
pub(crate) struct Failure {
    answer: Result<Response, FetchError>,
    /// Only requests whose address holds this, on their own or in a batch.
    at: Option<String>,
    /// Only requests that go by this method.
    by: Option<Method>,
    /// How many of those are answered as they should be before one meets it.
    spared: usize,
    /// How many more requests meet it; none for all.
    left: Option<usize>,
    /// The request is done all the same: only its answer is lost.
    done: bool,
}

impl Failure {
    /// Graph refuses with `status`, and `code` for why.
    pub fn refusing(status: u16, code: &str) -> Self {
        let body = json!({ "error": { "code": code, "message": "detail" } }).to_string().into_bytes();
        Self::answering(Response { status, content_type: Some(JSON.to_owned()), retry_after: None, body })
    }

    /// Graph starts a list as if all were well, and fails partway: why is written into the middle of it.
    pub fn midway() -> Self {
        let error = json!({ "error": { "code": "ErrorItemNotFound", "message": "detail" } });
        let body = format!(r#"{{"value":[{{"id":"m1"}}{error}"#).into_bytes();
        Self::answering(Response { status: 200, content_type: Some(JSON.to_owned()), retry_after: None, body })
    }

    /// Something on the way answers with a page of its own.
    pub fn page(status: u16) -> Self {
        let body = b"<!DOCTYPE html><title>Blocked</title>".to_vec();
        Self::answering(Response { status, content_type: Some("text/html".to_owned()), retry_after: None, body })
    }

    /// The connection fails.
    pub fn cut_off(error: FetchError) -> Self {
        Self { answer: Err(error), at: None, by: None, spared: 0, left: None, done: false }
    }

    fn answering(response: Response) -> Self {
        Self { answer: Ok(response), at: None, by: None, spared: 0, left: None, done: false }
    }

    /// Only for requests whose address holds `at`, on their own or in a batch.
    pub fn at(self, at: &str) -> Self {
        Self { at: Some(at.to_owned()), ..self }
    }

    /// Only for requests that go by `method`.
    pub fn by(self, method: Method) -> Self {
        Self { by: Some(method), ..self }
    }

    /// Only once `spared` it is for were answered as they should be.
    pub fn after(self, spared: usize) -> Self {
        Self { spared, ..self }
    }

    /// For the next `times` it is for alone.
    pub fn times(self, times: usize) -> Self {
        Self { left: Some(times), ..self }
    }

    /// The next `times` it is for are done all the same.
    pub fn though_done(self) -> Self {
        Self { done: true, ..self }
    }

    /// Graph asks to be left alone for `seconds`.
    pub fn retry_after(mut self, seconds: u64) -> Self {
        if let Ok(answer) = &mut self.answer {
            answer.retry_after = Some(Duration::from_secs(seconds));
        }
        self
    }
}

/// What a request meets.
pub(super) struct Met {
    pub answer: Result<Response, FetchError>,
    /// It is done first.
    pub done: bool,
}

/// What `request` meets of `failures`, counted: the first that is for it. A request `within` a batch
/// meets only those for what it names.
pub(super) fn meet(failures: &mut [Failure], request: &Request, within: bool) -> Option<Met> {
    let is_for = |failure: &Failure| {
        let is_there = match &failure.at {
            Some(at) => request.url.contains(at.as_str()),
            None => !within,
        };
        is_there && failure.by.is_none_or(|method| method == request.method)
    };
    let index = failures.iter().position(|failure| failure.left != Some(0) && is_for(failure))?;
    let failure = &mut failures[index];
    if failure.spared > 0 {
        failure.spared -= 1;
        return None;
    }
    if let Some(left) = &mut failure.left {
        *left -= 1;
    }
    Some(Met { answer: failure.answer.clone(), done: failure.done })
}
