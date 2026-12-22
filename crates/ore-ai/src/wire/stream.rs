//! A provider's answer read as it comes: the events each provider sends while its model writes,
//! and the text they add up to.
//!
//! Every request asks for its answer this way, so the person reads it as it is written and can
//! stop it. A server that answers in one piece all the same is read at the end, as a whole
//! ([`answer`](super::answer)); so is any refusal, which never comes as events.

use serde_json::Value;

use super::{chat, gemini, is_cut_short, messages, refusal};
use crate::provider::Dialect;
use crate::{Failure, Provider};

/// An answer being listened to, from its first byte to its last.
#[derive(Debug)]
pub struct Listening {
    provider: Provider,
    /// The body so far, kept until it shows itself to be events.
    whole: Vec<u8>,
    /// The line being read.
    line: Vec<u8>,
    /// What the event being read carries.
    data: String,
    /// Whether the body is events.
    streams: bool,
    /// What the model wrote so far.
    text: String,
    ended: Option<Ended>,
}

/// What one event says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Heard {
    /// More of the answer.
    Text(String),
    /// The model wouldn't answer, whatever it wrote.
    Declined,
    /// The model stopped as it would to decline, having added nothing: declined, unless it
    /// wrote something before.
    Unwritten,
    /// The answer broke off.
    Failed(Failure),
    /// Nothing Ore shows: a beat, a count, the model's thinking.
    Nothing,
}

/// How an answer ended, other than well.
#[derive(Debug)]
enum Ended {
    Declined,
    Unwritten,
    /// The model had no room for more.
    CutShort,
    Failed(Failure),
}

impl Listening {
    /// Listening for `provider`'s answer.
    pub fn new(provider: Provider) -> Self {
        Self {
            provider,
            whole: Vec::new(),
            line: Vec::new(),
            data: String::new(),
            streams: false,
            text: String::new(),
            ended: None,
        }
    }

    /// Takes `bytes`, the next of the answer's body. The text they add to what the model wrote.
    pub fn hear(&mut self, bytes: &[u8]) -> String {
        if !self.streams {
            self.whole.extend_from_slice(bytes);
        }
        let mut added = String::new();
        for &byte in bytes {
            if byte == b'\n' {
                self.read_line(&mut added);
            } else {
                self.line.push(byte);
            }
        }
        added
    }

    /// What the model wrote so far.
    pub fn so_far(&self) -> &str {
        &self.text
    }

    /// The whole answer, its body having ended after `status`; or why there is none to use.
    pub fn end(mut self, status: u16) -> Result<String, Failure> {
        let mut added = String::new();
        self.read_line(&mut added);
        self.read_event(&mut added);
        if !self.streams {
            return super::answer(self.provider, status, &self.whole);
        }
        match self.ended {
            Some(Ended::Failed(why)) => return Err(why),
            Some(Ended::Declined) => return Err(Failure::Declined),
            Some(Ended::Unwritten) if self.text.trim().is_empty() => return Err(Failure::Declined),
            Some(Ended::CutShort) => return Err(Failure::CutShort(self.text.trim().to_owned())),
            Some(Ended::Unwritten) | None => {}
        }
        if !(200..300).contains(&status) {
            return Err(refusal(status, None));
        }
        let text = self.text.trim();
        if text.is_empty() { Err(Failure::Empty) } else { Ok(text.to_owned()) }
    }

    /// Reads the line just ended: more of an event, or, empty, the end of one.
    fn read_line(&mut self, added: &mut String) {
        let line = std::mem::take(&mut self.line);
        let line = String::from_utf8_lossy(&line);
        let line = line.strip_suffix('\r').unwrap_or(&line);
        if line.is_empty() {
            self.read_event(added);
        } else if let Some(data) = line.strip_prefix("data:") {
            if !self.streams {
                self.streams = true;
                self.whole = Vec::new();
            }
            if !self.data.is_empty() {
                self.data.push('\n');
            }
            self.data.push_str(data.strip_prefix(' ').unwrap_or(data));
        }
        // An event's name, its id and comments say nothing its data doesn't.
    }

    /// Takes in the event just ended, when it carried anything.
    fn read_event(&mut self, added: &mut String) {
        let data = std::mem::take(&mut self.data);
        // Once an answer ended other than well, what follows changes nothing.
        if data.is_empty() || matches!(self.ended, Some(Ended::Failed(_) | Ended::Declined)) {
            return;
        }
        let Ok(value) = serde_json::from_str::<Value>(&data) else {
            // OpenAI's last event is the word `[DONE]`.
            return;
        };
        let heard = match self.provider.dialect() {
            Dialect::Chat => chat::heard(&value),
            Dialect::Gemini => gemini::heard(&value),
            Dialect::Messages => messages::heard(&value),
        };
        match heard {
            Heard::Text(text) => {
                self.text.push_str(&text);
                added.push_str(&text);
            }
            Heard::Declined => self.ended = Some(Ended::Declined),
            Heard::Unwritten => self.ended = Some(Ended::Unwritten),
            Heard::Failed(why) => self.ended = Some(Ended::Failed(why)),
            Heard::Nothing => {}
        }
        // An event may say so along with the last words that fitted.
        if self.ended.is_none() && is_cut_short(self.provider, &value) {
            self.ended = Some(Ended::CutShort);
        }
    }
}

#[cfg(test)]
mod tests;
