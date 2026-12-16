//! The mail a request is about, read before the request goes: what a chat's question is asked
//! about, what the autopilot goes through, and the mail the person sent that their style is
//! learned from.
//!
//! Either can be about dozens of messages, most of them never shown in the reader. Their bodies
//! come through the same [`Bodies`] the reader shows from, a few at a time, each kept only until
//! what it says is written down here; a message whose body can't be had gives its preview
//! instead.
//!
//! A chat's question may read files that came with its mail too. The disk holds a message's files
//! once it holds what the message says, so they are read after the mail, whole and all at once
//! ([`Files`]); one the disk doesn't hold, or that isn't what its mail says it is, is left out
//! and named for the person to be told.
//!
//! The request is ready for the model once every message it reads has its words, and its files
//! are read.

use std::collections::HashMap;
use std::sync::Arc;

use ore_ai::{AskId, FilesRead, ReadFile, Task, style};
use ore_core::document::{fresh, markdown, plain};
use ore_core::{Document, MailStore, MessageId};
use ore_feature_assistant::Asked;
use ore_feature_autopilot::Wanted;
use ore_feature_reader::Reading;
use ore_ui::format;

use crate::app::Bodies;
use crate::app::files::FileRef;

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
    files: Files,
}

/// Where reading a request's files stands.
enum Files {
    /// They are read once its mail is.
    Waiting,
    /// The disk is reading them.
    Reading,
    /// Those that could be read, as they were: none for a request that reads no file.
    Read(Vec<ReadFile>),
}

/// What a request that waits for its mail is.
enum About {
    /// A question of the chat's, about the mail it reads.
    Chat(Asked),
    /// An errand of the autopilot's, over the mail it goes through.
    Errand(Wanted),
    /// How the person writes, learned from these messages they sent.
    Style(Vec<MessageId>),
}

/// A request whose mail is read, as request `ask`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Ready {
    /// A question of the chat's, to ask the model as `task`, `left_out` of its messages too many
    /// to go.
    Chat { ask: AskId, task: Task, left_out: usize },
    /// An errand of the autopilot's, to ask the model as `task`.
    Errand { ask: AskId, task: Task },
    /// A style to learn from `samples`, the person's sent mail written out; none when too few of
    /// the messages say anything.
    Style { ask: AskId, samples: Option<String> },
}

impl About {
    /// The messages whose bodies it waits for: those it reads, and those its files came with.
    fn messages(&self) -> Box<dyn Iterator<Item = MessageId> + '_> {
        match self {
            Self::Chat(asked) => {
                Box::new(asked.reading.messages().chain(asked.reading.files.iter().map(|file| file.message)))
            }
            Self::Errand(wanted) => Box::new(wanted.reading.messages()),
            Self::Style(messages) => Box::new(messages.iter().copied()),
        }
    }

    /// What `document` says for it, without the history it quotes: as Markdown, which keeps a
    /// conversation's shape for a question or an errand; as plain text, the person's words alone, for a style.
    fn words(&self, document: &Document) -> String {
        match self {
            Self::Chat(_) | Self::Errand(_) => markdown(fresh(document).blocks()),
            Self::Style(_) => plain(fresh(document).blocks()),
        }
    }
}

impl Reads {
    /// Has the chat's question `asked` wait, as request `ask`, for its mail to be read.
    pub(crate) fn add(&mut self, ask: AskId, asked: Asked) {
        let files = if asked.reading.files.is_empty() { Files::Read(Vec::new()) } else { Files::Waiting };
        self.waiting.push(Read { ask, about: About::Chat(asked), said: HashMap::new(), files });
    }

    /// Has the autopilot's errand `wanted` wait, as request `ask`, for its mail to be read.
    pub(crate) fn add_errand(&mut self, ask: AskId, wanted: Wanted) {
        let files = Files::Read(Vec::new());
        self.waiting.push(Read { ask, about: About::Errand(wanted), said: HashMap::new(), files });
    }

    /// Has a style wait, as request `ask`, for `messages`, mail the person sent, to be read.
    pub(crate) fn add_style(&mut self, ask: AskId, messages: Vec<MessageId>) {
        let files = Files::Read(Vec::new());
        self.waiting.push(Read { ask, about: About::Style(messages), said: HashMap::new(), files });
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

    /// The files to have the disk read now, each request's together: those of the requests whose
    /// mail is all read, which then wait for them ([`Reads::files_read`]).
    pub(crate) fn files_wanted(&mut self) -> Vec<(AskId, Vec<FileRef>)> {
        let mut wanted = Vec::new();
        for read in &mut self.waiting {
            if let (Files::Waiting, About::Chat(asked)) = (&read.files, &read.about)
                && read.is_said()
            {
                let files = asked.reading.files.iter().map(|file| FileRef::new(file.message, &file.part));
                wanted.push((read.ask, files.collect()));
                read.files = Files::Reading;
            }
        }
        wanted
    }

    /// Takes in what the disk read of request `ask`'s files, `data`, in the order they were asked
    /// for. The names of those left out: one the disk doesn't hold, or that isn't what its mail
    /// says it is.
    pub(crate) fn files_read(&mut self, ask: AskId, data: Vec<Option<Arc<[u8]>>>) -> Vec<String> {
        let Some(read) = self.waiting.iter_mut().find(|read| read.ask == ask) else { return Vec::new() };
        let (Files::Reading, About::Chat(asked)) = (&read.files, &read.about) else { return Vec::new() };
        let FilesRead { read: files, left_out } = FilesRead::of(&asked.reading.files, data);
        read.files = Files::Read(files);
        left_out
    }

    /// Takes out the requests whose mail is all read and whose files are, each written out for
    /// the model with the mail in `store`.
    pub(crate) fn ready(&mut self, store: &MailStore) -> Vec<Ready> {
        let (ready, waiting) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|read| read.is_said() && matches!(read.files, Files::Read(_)));
        self.waiting = waiting;
        ready.into_iter().map(|read: Read| read.written(store)).collect()
    }
}

impl Read {
    /// Whether every message it waits for has its words.
    fn is_said(&self) -> bool {
        self.about.messages().all(|message| self.said.contains_key(&message))
    }

    /// The request written out for the model, its mail in it: each message as it was read, or
    /// its preview where its body couldn't be had, and the files that were read.
    fn written(self, store: &MailStore) -> Ready {
        let Self { ask, about, said, files } = self;
        let said = |message: MessageId| said.get(&message).map(String::as_str).filter(|said| !said.trim().is_empty());
        let brief = |reading: &ore_ai::Reading| {
            ore_ai::brief(store, reading, format::long_date, |message| {
                said(message.id).map_or_else(|| message.preview.clone(), str::to_owned)
            })
        };
        match about {
            About::Chat(Asked { reading, mut question }) => {
                let brief = brief(&reading);
                question.mail = brief.text;
                if let Files::Read(files) = files {
                    question.files = files;
                }
                Ready::Chat { ask, task: Task::Chat(question), left_out: brief.left_out }
            }
            About::Errand(Wanted { reading, mut errand }) => {
                errand.mail = brief(&reading).text;
                Ready::Errand { ask, task: Task::Suggest(errand) }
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
