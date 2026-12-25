//! (Tests only.) A service's sign-in server, and a token server that answers as told.

use std::sync::Mutex;

use ore_net::{FetchError, Http, Request, Response};

use crate::Client;

pub(crate) fn client() -> Client {
    Client {
        service: "Example",
        authorize: "https://accounts.example/authorize".to_owned(),
        token: "https://accounts.example/token".to_owned(),
        revoke: Some("https://accounts.example/revoke".to_owned()),
        id: "ore-desktop".to_owned(),
        secret: None,
        scopes: vec!["openid".to_owned(), "mail".to_owned()],
        mail_scope: Some("mail".to_owned()),
    }
}

/// A token server that answers each request with the next of its answers, and keeps what it was
/// asked. Out of answers, it can't be reached.
pub(crate) struct Server {
    answers: Mutex<Vec<Response>>,
    asked: Mutex<Vec<Request>>,
}

impl Server {
    pub(crate) fn answering(answers: Vec<Response>) -> Self {
        Self { answers: Mutex::new(answers), asked: Mutex::default() }
    }

    pub(crate) fn asked(&self) -> Vec<Request> {
        self.asked.lock().unwrap().clone()
    }

    pub(crate) fn will_answer(&self, answer: Response) {
        self.answers.lock().unwrap().push(answer);
    }
}

impl Http for Server {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        self.asked.lock().unwrap().push(request.clone());
        let mut answers = self.answers.lock().unwrap();
        if answers.is_empty() { Err(FetchError::Unreachable("no answer".to_owned())) } else { Ok(answers.remove(0)) }
    }
}

pub(crate) fn answer(status: u16, json: &str) -> Response {
    Response {
        status,
        content_type: Some("application/json".to_owned()),
        retry_after: None,
        body: json.as_bytes().to_vec(),
    }
}
