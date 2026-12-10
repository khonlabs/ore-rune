//! The mail a chat's question is asked about, read before the question goes.
//!
//! A chat can be about dozens of messages, most of them never shown in the reader. Their bodies
//! come through the same [`Bodies`] the reader shows from, a few at a time, each kept only until
//! what it says is written down here; a message whose body can't be had gives its preview
//! instead. The question is ready for the model once every message it reads has its words.

use std::collections::HashMap;

use ore_ai::{AskId, Task};
use ore_core::document::{fresh, markdown};
use ore_core::{MailStore, MessageId};
use ore_feature_assistant::Asked;
use ore_feature_reader::Reading;
use ore_ui::format;

use crate::app::Bodies;

/// How many bodies are read at once for the questions that wait.
const AT_ONCE: usize = 8;

/// The questions waiting for their mail to be read, the first asked first.
#[derive(Default)]
pub(crate) struct Reads {
    waiting: Vec<Read>,
}

/// One question, and what is read for it so far.
struct Read {
    ask: AskId,
    asked: Asked,
    /// What each message read so far says, as Markdown; nothing for one whose body can't be had.
    said: HashMap<MessageId, String>,
}

/// A question whose mail is read: what to ask the model as request `ask`, `left_out` of its
/// messages too many to go.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Ready {
    pub(crate) ask: AskId,
    pub(crate) task: Task,
    pub(crate) left_out: usize,
}

impl Reads {
    /// Has `asked` wait, as request `ask`, for its mail to be read.
    pub(crate) fn add(&mut self, ask: AskId, asked: Asked) {
        self.waiting.push(Read { ask, asked, said: HashMap::new() });
    }

    /// Lets go of request `ask`: the person no longer waits for it.
    pub(crate) fn drop(&mut self, ask: AskId) {
        self.waiting.retain(|read| read.ask != ask);
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// The messages whose bodies are wanted now: the next few not read yet, the first question's
    /// first.
    pub(crate) fn wanted(&self) -> Vec<MessageId> {
        let mut wanted = Vec::new();
        for read in &self.waiting {
            for message in read.asked.reading.messages().filter(|message| !read.said.contains_key(message)) {
                if wanted.len() == AT_ONCE {
                    return wanted;
                }
                if !wanted.contains(&message) {
                    wanted.push(message);
                }
            }
        }
        wanted
    }

    /// Writes down what the wanted bodies that came to `bodies` say. True when any had come, so
    /// others are wanted now.
    pub(crate) fn take(&mut self, bodies: &Bodies) -> bool {
        let mut took = false;
        for message in self.wanted() {
            let said = match bodies.reading(message) {
                Reading::Pending => continue,
                Reading::Read(document) => markdown(fresh(document).blocks()),
                Reading::Unavailable | Reading::Failed(_) => String::new(),
            };
            for read in &mut self.waiting {
                if read.asked.reading.messages().any(|read| read == message) {
                    read.said.insert(message, said.clone());
                }
            }
            took = true;
        }
        took
    }

    /// Takes out the questions whose mail is all read, each written out for the model with the
    /// mail in `store`.
    pub(crate) fn ready(&mut self, store: &MailStore) -> Vec<Ready> {
        let (ready, waiting) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|read| read.asked.reading.messages().all(|message| read.said.contains_key(&message)));
        self.waiting = waiting;
        ready.into_iter().map(|read: Read| read.written(store)).collect()
    }
}

impl Read {
    /// The question written out for the model, its mail in it.
    fn written(self, store: &MailStore) -> Ready {
        let Self { ask, asked: Asked { reading, mut question }, said } = self;
        let brief = ore_ai::brief(store, &reading, format::long_date, |message| {
            match said.get(&message.id).filter(|said| !said.trim().is_empty()) {
                Some(said) => said.clone(),
                None => message.preview.clone(),
            }
        });
        question.mail = brief.text;
        Ready { ask, task: Task::Chat(question), left_out: brief.left_out }
    }
}

#[cfg(test)]
mod tests;
