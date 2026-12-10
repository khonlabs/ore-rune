//! One chat: what it is about, what was said in it, and where the question being asked stands.
//!
//! A question goes to the host with the mail it is asked about ([`Event::Asked`]); the host reads
//! what those messages say, then asks the model ([`Event::Sent`]), whose answer comes as it is
//! written ([`Event::Wrote`]) and then whole ([`Event::Came`]). Only then is the exchange kept in
//! the chat. Stopping keeps what the model had written, and puts the question back to be asked
//! again when it had written nothing.

use std::rc::Rc;

use ore_ai::{AskId, Failure, Numbers, Reading, Reply, Source, Turn};
use ore_core::MailStore;
use ore_ui::format;
use rune::{Selector, TextEdit};

use crate::adding::{self, Adding};

/// The most people of its mail a chat suggests adding the mail with.
const SUGGESTED: usize = 2;

/// One chat in the panel, by a number of its own: its place among the chats changes as they
/// come and go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ChatId(pub(crate) u64);

/// A chat beside the mail.
#[derive(Debug)]
pub(crate) struct Chat {
    pub(crate) id: ChatId,
    /// The mail it is about: the conversation that was open when it began, or the messages
    /// chosen then. None for a chat begun with no message chosen.
    pub(crate) about: Option<Source>,
    /// Mail the person had it read besides, in the order they added it.
    pub(crate) added: Vec<Source>,
    /// The mention the person is typing to add more.
    pub(crate) adding: Adding,
    /// The numbers its messages are cited by, kept for as long as the chat is.
    pub(crate) numbers: Numbers,
    /// What was asked and answered, oldest first.
    pub(crate) exchanges: Vec<Exchange>,
    pub(crate) phase: Phase,
    /// What the person is typing to ask.
    pub(crate) field: TextEdit,
    /// The mail a question would be asked about now, kept until the mail or the chat's sources
    /// change.
    reading: Selector<Reading>,
    /// The mail it suggests adding, kept as long.
    suggested: Selector<Vec<Source>>,
}

/// A question and the model's answer to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Exchange {
    pub(crate) question: String,
    /// The answer as the model wrote it.
    pub(crate) answer: String,
    /// The answer read for showing.
    pub(crate) reply: Reply,
    /// How many messages the model wasn't given, the mail being more than it reads at once.
    pub(crate) left_out: usize,
}

impl Exchange {
    pub(crate) fn new(question: String, answer: String, left_out: usize) -> Self {
        let reply = Reply::parse(&answer);
        Self { question, answer, reply, left_out }
    }
}

/// Where the question being asked stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Phase {
    /// None is: the chat waits for the person.
    #[default]
    Idle,
    /// One is with the host.
    Asking(Asking),
    /// The last one came to nothing, for this reason.
    Failed { question: String, why: Failure },
}

/// A question on its way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asking {
    /// The request it went to the host as.
    pub(crate) ask: AskId,
    pub(crate) question: String,
    pub(crate) stage: Stage,
}

/// How far a question on its way has come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// The host is reading what the messages say.
    Reading,
    /// The model has it, and has written this much of its answer.
    Answering { written: String, reply: Reply, left_out: usize },
}

/// What happens to a chat's question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// The person asked `question`, which went to the host as `ask`.
    Asked { ask: AskId, question: String },
    /// The mail was read and the question went to the model, `left_out` messages not given it.
    Sent { ask: AskId, left_out: usize },
    /// The model wrote `more` of its answer to `ask`.
    Wrote { ask: AskId, more: String },
    /// The answer to `ask` came whole, or why none did.
    Came { ask: AskId, answer: Result<String, Failure> },
    /// The person stopped waiting.
    Stop,
}

/// What the caller does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// Keep the exchange in the chat: it is done.
    Keep(Exchange),
    /// Have the host stop working on `ask`, and keep what the model had written.
    StopAndKeep {
        ask: AskId,
        exchange: Exchange,
    },
    /// Have the host stop working on `ask`, and put the question back for the person to ask
    /// again: the model had written nothing.
    StopAndRestore {
        ask: AskId,
        question: String,
    },
}

/// Moves `phase` on by `event`: the effect for the caller, and whether what shows changed.
pub(crate) fn step(phase: &mut Phase, event: Event) -> (Effect, bool) {
    match (&mut *phase, event) {
        (Phase::Idle | Phase::Failed { .. }, Event::Asked { ask, question }) => {
            *phase = Phase::Asking(Asking { ask, question, stage: Stage::Reading });
            (Effect::None, true)
        }
        (Phase::Asking(asking), Event::Sent { ask, left_out })
            if asking.ask == ask && asking.stage == Stage::Reading =>
        {
            asking.stage = Stage::Answering { written: String::new(), reply: Reply::default(), left_out };
            (Effect::None, true)
        }
        (Phase::Asking(asking), Event::Wrote { ask, more }) if asking.ask == ask => {
            let Stage::Answering { written, reply, .. } = &mut asking.stage else { return (Effect::None, false) };
            written.push_str(&more);
            let read = Reply::parse(written);
            let changed = read != *reply;
            *reply = read;
            (Effect::None, changed)
        }
        (Phase::Asking(asking), Event::Came { ask, answer }) if asking.ask == ask => {
            let question = std::mem::take(&mut asking.question);
            let left_out = asking.stage.left_out();
            let (next, effect) = match answer {
                Ok(answer) => match Exchange::new(question.clone(), answer, left_out) {
                    exchange if exchange.reply.is_empty() => {
                        (Phase::Failed { question, why: Failure::Empty }, Effect::None)
                    }
                    exchange => (Phase::Idle, Effect::Keep(exchange)),
                },
                Err(why) => (Phase::Failed { question, why }, Effect::None),
            };
            *phase = next;
            (effect, true)
        }
        (Phase::Asking(asking), Event::Stop) => {
            let (ask, question) = (asking.ask, std::mem::take(&mut asking.question));
            let effect = match &asking.stage {
                Stage::Answering { written, reply, left_out } if !reply.is_empty() => {
                    Effect::StopAndKeep { ask, exchange: Exchange::new(question, written.clone(), *left_out) }
                }
                Stage::Reading | Stage::Answering { .. } => Effect::StopAndRestore { ask, question },
            };
            *phase = Phase::Idle;
            (effect, true)
        }
        (_, Event::Asked { .. } | Event::Sent { .. } | Event::Wrote { .. } | Event::Came { .. } | Event::Stop) => {
            (Effect::None, false)
        }
    }
}

impl Stage {
    fn left_out(&self) -> usize {
        match self {
            Self::Reading => 0,
            Self::Answering { left_out, .. } => *left_out,
        }
    }
}

impl Chat {
    pub(crate) fn new(id: ChatId, about: Option<Source>) -> Self {
        Self {
            id,
            about,
            added: Vec::new(),
            adding: Adding::Idle,
            numbers: Numbers::default(),
            exchanges: Vec::new(),
            phase: Phase::Idle,
            field: TextEdit::default(),
            reading: Selector::new(),
            suggested: Selector::new(),
        }
    }

    /// The chat about the same mail, begun again: nothing said in it, nothing typed. The mail
    /// the person added is theirs to take out.
    pub(crate) fn begun_again(&self) -> Self {
        Self { added: self.added.clone(), ..Self::new(self.id, self.about.clone()) }
    }

    /// Whether nothing was asked in it, nothing is typed to ask and no mail was added: a chat
    /// to let go of once the person leaves it.
    pub(crate) fn is_untouched(&self) -> bool {
        self.exchanges.is_empty()
            && self.phase == Phase::Idle
            && self.field.text.trim().is_empty()
            && self.added.is_empty()
    }

    /// Whether it waits for the answer to `ask`.
    pub(crate) fn waits_for(&self, ask: AskId) -> bool {
        matches!(&self.phase, Phase::Asking(asking) if asking.ask == ask)
    }

    pub(crate) fn is_asking(&self) -> bool {
        matches!(self.phase, Phase::Asking(_))
    }

    /// The mail the model reads, in the order it reads it: what the chat is about, then what
    /// the person added.
    pub(crate) fn sources(&self) -> Vec<Source> {
        self.about.iter().chain(&self.added).cloned().collect()
    }

    /// Has the chat read `source` too. False when it reads that mail already.
    pub(crate) fn add(&mut self, source: Source, store: &MailStore) -> bool {
        if self.sources().iter().any(|read| read.is_same(&source, store)) {
            return false;
        }
        self.added.push(source);
        true
    }

    /// Takes out the source at `at` among [`sources`](Self::sources), where the person added
    /// it: what the chat is about stays. The numbers its messages were cited by stay theirs.
    pub(crate) fn take_out(&mut self, at: usize) {
        if let Some(added) = at.checked_sub(self.about.iter().count())
            && added < self.added.len()
        {
            self.added.remove(added);
        }
    }

    /// Whether the person added the source at `at` among [`sources`](Self::sources), so can
    /// take it out.
    pub(crate) fn is_added(&self, at: usize) -> bool {
        at >= self.about.iter().count()
    }

    /// Mail worth adding with one press: the mail with the people the chat's own mail is
    /// exchanged with, where they have mail it doesn't read yet.
    pub(crate) fn suggested(&self, store: &MailStore) -> Rc<Vec<Source>> {
        let sources = self.sources();
        self.suggested.get_or_compute((store.revision(), &sources), || {
            let reads: Vec<_> = self.reading(store).messages().collect();
            let (now, zone) = (format::now(), format::zone());
            adding::people_of(store, self.about.as_ref())
                .into_iter()
                .map(Source::Person)
                .filter(|person| !sources.iter().any(|read| read.is_same(person, store)))
                .filter(|person| person.found(store, now, &zone).messages.iter().any(|id| !reads.contains(id)))
                .take(SUGGESTED)
                .collect()
        })
    }

    /// The mail a question asked now would be asked about, as `store` holds it: each source's
    /// messages, numbered as the chat cites them. Messages no question has numbered yet read as
    /// they would be numbered.
    pub(crate) fn reading(&self, store: &MailStore) -> Rc<Reading> {
        let sources = self.sources();
        self.reading.get_or_compute((store.revision(), &sources, self.numbers.messages().len()), || {
            ore_ai::read(store, &sources, &mut self.numbers.clone(), format::now(), &format::zone())
        })
    }

    /// What was said so far, as a model is told it, then `question`.
    pub(crate) fn turns(&self, question: &str) -> Vec<Turn> {
        let mut turns = Vec::with_capacity(self.exchanges.len() * 2 + 1);
        for exchange in &self.exchanges {
            turns.push(Turn::person(exchange.question.clone()));
            turns.push(Turn::model(exchange.answer.clone()));
        }
        turns.push(Turn::person(question.to_owned()));
        turns
    }

    /// Moves the chat's question on by `event`, keeping an exchange that is done and putting back
    /// a question stopped unanswered. The request for the host to stop, and whether what shows
    /// changed.
    pub(crate) fn step(&mut self, event: Event) -> (Option<AskId>, bool) {
        let (effect, changed) = step(&mut self.phase, event);
        let stop = match effect {
            Effect::None => None,
            Effect::Keep(exchange) => {
                self.exchanges.push(exchange);
                None
            }
            Effect::StopAndKeep { ask, exchange } => {
                self.exchanges.push(exchange);
                Some(ask)
            }
            Effect::StopAndRestore { ask, question } => {
                // What the person typed meanwhile stays: it is the newer.
                if self.field.text.trim().is_empty() {
                    self.field.replace_text(question);
                }
                Some(ask)
            }
        };
        (stop, changed)
    }
}

#[cfg(test)]
mod tests;
