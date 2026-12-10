//! The mail a request is about, read before the request goes: what a chat's question is asked
//! about, and the mail the person sent that their style is learned from.
//!
//! Either can be about dozens of messages, most of them never shown in the reader. Their bodies
//! come through the same [`Bodies`] the reader shows from, a few at a time, each kept only until
//! what it says is written down here; a message whose body can't be had gives its preview
//! instead. The request is ready for the model once every message it reads has its words.

use std::collections::HashMap;

use ore_ai::{AskId, Task, style};
use ore_core::document::{fresh, markdown, plain};
use ore_core::{Document, MailStore, MessageId};
use ore_feature_assistant::Asked;
use ore_feature_reader::Reading;
use ore_ui::format;

use crate::app::Bodies;

/// How many bodies are read at once for the requests that wait.
const AT_ONCE: usize = 8;

/// The requests waiting for their mail to be read, the first asked first.
#[derive(Default)]
pub(crate) struct Reads {
    waiting: Vec<Read>,
}

/// One request, and what is read for it so far.
struct Read {
    ask: AskId,
    about: About,
    /// What each message read so far says; nothing for one whose body can't be had.
    said: HashMap<MessageId, String>,
}

/// What a request that waits for its mail is.
enum About {
    /// A question of the chat's, about the mail it reads.
    Chat(Asked),
    /// How the person writes, learned from these messages they sent.
    Style(Vec<MessageId>),
}

/// A request whose mail is read, as request `ask`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Ready {
    /// A question of the chat's, to ask the model as `task`, `left_out` of its messages too many
    /// to go.
    Chat { ask: AskId, task: Task, left_out: usize },
    /// A style to learn from `samples`, the person's sent mail written out; none when too few of
    /// the messages say anything.
    Style { ask: AskId, samples: Option<String> },
}

impl About {
    /// The messages it reads.
    fn messages(&self) -> Box<dyn Iterator<Item = MessageId> + '_> {
        match self {
            Self::Chat(asked) => Box::new(asked.reading.messages()),
            Self::Style(messages) => Box::new(messages.iter().copied()),
        }
    }

    /// What `document` says for it, without the history it quotes: as Markdown, which keeps a
    /// conversation's shape for a question; as plain text, the person's words alone, for a style.
    fn words(&self, document: &Document) -> String {
        match self {
            Self::Chat(_) => markdown(fresh(document).blocks()),
            Self::Style(_) => plain(fresh(document).blocks()),
        }
    }
}

impl Reads {
    /// Has the chat's question `asked` wait, as request `ask`, for its mail to be read.
    pub(crate) fn add(&mut self, ask: AskId, asked: Asked) {
        self.waiting.push(Read { ask, about: About::Chat(asked), said: HashMap::new() });
    }

    /// Has a style wait, as request `ask`, for `messages`, mail the person sent, to be read.
    pub(crate) fn add_style(&mut self, ask: AskId, messages: Vec<MessageId>) {
        self.waiting.push(Read { ask, about: About::Style(messages), said: HashMap::new() });
    }

    /// Lets go of request `ask`: the person no longer waits for it.
    pub(crate) fn drop(&mut self, ask: AskId) {
        self.waiting.retain(|read| read.ask != ask);
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// The messages whose bodies are wanted now: the next few not read yet, the first request's
    /// first.
    pub(crate) fn wanted(&self) -> Vec<MessageId> {
        let mut wanted = Vec::new();
        for read in &self.waiting {
            for message in read.about.messages().filter(|message| !read.said.contains_key(message)) {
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
            let reading = bodies.reading(message);
            if matches!(reading, Reading::Pending) {
                continue;
            }
            for read in &mut self.waiting {
                if read.about.messages().any(|read| read == message) {
                    let said = reading.document().map(|document| read.about.words(document)).unwrap_or_default();
                    read.said.insert(message, said);
                }
            }
            took = true;
        }
        took
    }

    /// Takes out the requests whose mail is all read, each written out for the model with the
    /// mail in `store`.
    pub(crate) fn ready(&mut self, store: &MailStore) -> Vec<Ready> {
        let (ready, waiting) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|read| read.about.messages().all(|message| read.said.contains_key(&message)));
        self.waiting = waiting;
        ready.into_iter().map(|read: Read| read.written(store)).collect()
    }
}

impl Read {
    /// The request written out for the model, its mail in it: each message as it was read, or
    /// its preview where its body couldn't be had.
    fn written(self, store: &MailStore) -> Ready {
        let Self { ask, about, said } = self;
        let said = |message: MessageId| said.get(&message).map(String::as_str).filter(|said| !said.trim().is_empty());
        match about {
            About::Chat(Asked { reading, mut question }) => {
                let brief = ore_ai::brief(store, &reading, format::long_date, |message| {
                    said(message.id).map_or_else(|| message.preview.clone(), str::to_owned)
                });
                question.mail = brief.text;
                Ready::Chat { ask, task: Task::Chat(question), left_out: brief.left_out }
            }
            About::Style(messages) => {
                let texts = messages
                    .iter()
                    .filter_map(|&id| said(id).or_else(|| store.message(id).map(|message| message.preview.as_str())));
                let (samples, count) = style::samples(texts);
                Ready::Style { ask, samples: (count >= style::FEWEST_SAMPLES).then_some(samples) }
            }
        }
    }
}

#[cfg(test)]
mod tests;
