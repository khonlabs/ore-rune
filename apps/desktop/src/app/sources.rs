//! Messages as files, as Gmail gives them: Download Message saves a message's source, as its server
//! keeps it, where the person chooses (`<subject>.eml`), and Forward as Attachment starts a new
//! message carrying each chosen message so. Either downloads the sources from their servers first
//! ([`App::download_source`]): [`Sources`] waits for them, and says what to do once every one has
//! come, or why one couldn't.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;

use ore_core::compose::forward_subject;
use ore_core::{MessageId, OutgoingAttachment, Platform, Prefill, filename};
use ore_feature_composer as composer;
use ore_mime::passing_on;
use rune::Tx;

use super::App;
use super::files::{Destination, Event as FileEvent, couldnt};
use super::sync::{Asked, Sourced};

/// The sources asked for, each request waiting for its messages'.
#[derive(Debug, Default)]
pub(crate) struct Sources {
    waiting: Vec<Waiting>,
}

/// A message's source, or why it couldn't be had.
type Source = Result<Arc<[u8]>, String>;

/// A request for sources: what it is for, and each message's source as it comes.
#[derive(Debug)]
struct Waiting {
    wanted: Wanted,
    /// Each message asked for, with its source once it has come; or why it couldn't be had.
    messages: Vec<(MessageId, Option<Source>)>,
}

/// What sources are wanted for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Wanted {
    /// To save the one message's at `to`, named `name`.
    Save { to: Destination, name: String },
    /// To forward them all, each a file named as `names` says, in the order asked.
    Forward { names: Vec<String> },
}

/// What happens to the sources.
#[derive(Debug)]
pub(crate) enum Event {
    /// The person asked for `messages`' sources, for `wanted`.
    Asked { messages: Vec<MessageId>, wanted: Wanted },
    /// A message's source came, or couldn't be had.
    Sourced(Sourced),
}

/// What the caller does.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Save `data` at `to`, named `name`.
    Save { name: String, data: Arc<[u8]>, to: Destination },
    /// Start a message forwarding `messages` as `files`, the first one's account writing it.
    Forward { messages: Vec<MessageId>, files: Vec<OutgoingAttachment> },
    /// Tell the person, in a sentence.
    Tell(String),
}

impl Sources {
    pub(crate) fn step(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Asked { messages, wanted } => {
                let messages = messages.into_iter().map(|message| (message, None)).collect();
                self.waiting.push(Waiting { wanted, messages });
                Vec::new()
            }
            Event::Sourced(Sourced { message, source }) => {
                for waiting in &mut self.waiting {
                    for (id, got) in &mut waiting.messages {
                        if *id == message && got.is_none() {
                            *got = Some(source.clone());
                        }
                    }
                }
                let (done, waiting) = std::mem::take(&mut self.waiting)
                    .into_iter()
                    .partition(|waiting| waiting.messages.iter().all(|(_, got)| got.is_some()));
                self.waiting = waiting;
                done.into_iter().flat_map(Waiting::finish).collect()
            }
        }
    }

    /// Calls each message asked for as `now` calls it: one that gave way to another is that one from
    /// then on (`MailStore::goes_on_as`).
    pub(crate) fn rename(&mut self, now: impl Fn(MessageId) -> MessageId) {
        for (message, _) in self.waiting.iter_mut().flat_map(|waiting| &mut waiting.messages) {
            *message = now(*message);
        }
    }

    /// Whether `message`'s source is waited for: it comes once, for every request waiting.
    fn waits_for(&self, message: MessageId) -> bool {
        self.waiting.iter().any(|waiting| waiting.messages.iter().any(|(id, got)| *id == message && got.is_none()))
    }

    /// The names of the files messages are being saved as.
    pub(crate) fn saving(&self) -> impl Iterator<Item = &str> {
        self.waiting.iter().filter_map(|waiting| match &waiting.wanted {
            Wanted::Save { name, .. } => Some(name.as_str()),
            Wanted::Forward { .. } => None,
        })
    }

    /// Whether nothing waits for a source.
    pub(crate) fn is_idle(&self) -> bool {
        self.waiting.is_empty()
    }
}

impl Waiting {
    /// What to do now that every source asked for has come, or couldn't be had.
    fn finish(self) -> Vec<Effect> {
        let got = self.messages.into_iter().map(|(message, got)| (message, got.unwrap_or_else(|| Err(String::new()))));
        match self.wanted {
            Wanted::Save { to, name } => match got.into_iter().next() {
                Some((_, Ok(data))) => vec![Effect::Save { name, data, to }],
                Some((_, Err(why))) => vec![Effect::Tell(couldnt("download", &[name], &why))],
                None => Vec::new(),
            },
            Wanted::Forward { names } => {
                let mut effects = Vec::new();
                let (mut messages, mut files) = (Vec::new(), Vec::new());
                for ((message, got), name) in got.zip(names) {
                    match got {
                        Ok(data) => {
                            // The person forwards what it says, not who their copy says it went to unseen.
                            let data = match passing_on::for_others(&data) {
                                Cow::Borrowed(_) => data,
                                Cow::Owned(data) => data.into(),
                            };
                            messages.push(message);
                            files.push(OutgoingAttachment { name, mime_type: "message/rfc822".to_owned(), data });
                        }
                        Err(why) => effects.push(Effect::Tell(couldnt("forward", &[name], &why))),
                    }
                }
                if !files.is_empty() {
                    effects.insert(0, Effect::Forward { messages, files });
                }
                effects
            }
        }
    }
}

/// The file `subject`'s message is saved or forwarded as, which `is_taken` says no other has:
/// `<subject>.eml`, or `<subject> (2).eml` after another of that name.
fn file_name(subject: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let subject = subject.trim();
    let subject = if subject.is_empty() { "Message" } else { subject };
    filename::free(subject, "eml", Platform::current(), is_taken)
}

/// The files the messages of `subjects` are forwarded as, each apart from the others: also where a
/// folder takes "Plans" and "plans" for one name, as they do on macOS and Windows.
fn file_names(subjects: &[&str]) -> Vec<String> {
    let mut given = HashSet::new();
    let mut names = Vec::with_capacity(subjects.len());
    for subject in subjects {
        let name = file_name(subject, |name| given.contains(&name.to_lowercase()));
        given.insert(name.to_lowercase());
        names.push(name);
    }
    names
}

/// Messages as files, from the window.
impl App {
    /// Asks where to save `message`, as the person's downloads and its subject suggest, then saves
    /// its source there once its server has given it.
    pub(crate) fn download_message(&mut self, message: MessageId, tx: &mut Tx) {
        let Some(found) = self.store.message(message) else { return };
        let name = file_name(found.display_subject(), |_| false);
        self.ask_where("Download Message", name, tx, move |app, name, to, tx| {
            app.ask_sources(vec![message], Wanted::Save { to, name }, tx);
        });
    }

    /// Starts a new message carrying `messages` as files, once their servers have given them.
    pub(crate) fn forward_as_attachment(&mut self, messages: Vec<MessageId>, tx: &mut Tx) {
        let found = messages.into_iter().filter_map(|message| self.store.message(message));
        let (messages, subjects): (Vec<MessageId>, Vec<&str>) =
            found.map(|message| (message.id, message.display_subject())).unzip();
        let names = file_names(&subjects);
        if !messages.is_empty() {
            self.ask_sources(messages, Wanted::Forward { names }, tx);
        }
    }

    /// Asks the servers of `messages` for their sources, for `wanted`; those no server gives are
    /// said at once.
    fn ask_sources(&mut self, messages: Vec<MessageId>, wanted: Wanted, tx: &mut Tx) {
        let asking: Vec<MessageId> =
            messages.iter().copied().filter(|&message| !self.sources.waits_for(message)).collect();
        let effects = self.sources.step(Event::Asked { messages, wanted });
        self.run_sources(effects, tx);
        for message in asking {
            let source = match self.download_source(message) {
                Asked::Downloading => continue,
                Asked::Failed(why) => Err(why.to_string()),
                Asked::Nowhere => Err("it isn’t on a server Ore reaches".to_owned()),
            };
            self.sourced(Sourced { message, source }, tx);
        }
    }

    /// Takes in a source its server gave, or couldn't. True when what the window shows changed:
    /// a composer opened, or the person is told why it couldn't.
    pub(super) fn sourced(&mut self, sourced: Sourced, tx: &mut Tx) -> bool {
        let effects = self.sources.step(Event::Sourced(sourced));
        let changed = !effects.is_empty();
        self.run_sources(effects, tx);
        changed
    }

    /// Does what the sources ask.
    fn run_sources(&mut self, effects: Vec<Effect>, tx: &mut Tx) {
        for effect in effects {
            match effect {
                Effect::Save { name, data, to } => self.step_files(FileEvent::SaveHeld { name, data, to }, tx),
                Effect::Forward { messages, files } => {
                    let account = messages.first().and_then(|&message| self.store.message(message)).map(|m| m.account);
                    // One message forwards under its subject, as a forward does; several under none.
                    let subject = match messages.as_slice() {
                        [only] => self.store.message(*only).map(|m| forward_subject(&m.subject)),
                        _ => None,
                    };
                    let prefill = Prefill { account, subject: subject.unwrap_or_default(), ..Prefill::default() };
                    composer::open_with_files(self, &prefill, files);
                }
                Effect::Tell(problem) => self.tell(problem),
            }
        }
    }
}

#[cfg(test)]
mod tests;
