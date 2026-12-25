//! Excerpts of bodies for search results: where in its body each result on screen has the words
//! the search marks. Cut by the host, off the UI thread, from the text search reads; a row shows
//! its preview until its excerpt comes, and keeps it when its body doesn't hold the words: that body
//! is looked through again once bodies are found in later text, which may be its own, come since.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use ore_core::MessageId;
use ore_core::search::Needle;

/// Words to cut excerpts around and the messages to cut them from: what the list asks the host
/// for ([`MessageListHost::cut_excerpts`](crate::MessageListHost::cut_excerpts)), and hands back
/// with what was cut ([`excerpts_cut`](crate::excerpts_cut)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExcerptRequest {
    words: Vec<Needle>,
    messages: Vec<MessageId>,
    /// How far the store's text had come as the search's bodies were found.
    text: Option<u64>,
}

impl ExcerptRequest {
    /// What to cut each excerpt around: from just before the first of them, as
    /// [`excerpt`](ore_core::search::excerpt) cuts it.
    pub fn words(&self) -> &[Needle] {
        &self.words
    }

    pub fn messages(&self) -> &[MessageId] {
        &self.messages
    }
}

/// What has come of a result's excerpt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Round<'a> {
    /// It is still to be cut.
    Coming,
    /// The words are in the body, and this is round them.
    Words(&'a str),
    /// The body doesn't hold the words.
    Nothing,
}

/// The excerpts asked for and cut around one search's words.
#[derive(Debug, Default)]
pub(crate) struct Excerpts {
    words: Vec<Needle>,
    excerpts: HashMap<MessageId, Excerpt>,
}

#[derive(Debug)]
enum Excerpt {
    /// Asked of the host.
    Asked,
    Cut(String),
    /// The body doesn't hold the words, in the text looked through last, or being looked through.
    Nothing(Option<u64>),
}

impl Excerpts {
    /// Asks for the excerpts around `words` of those of `messages` not asked for yet, or whose body
    /// held none of them in text before `text`; excerpts around other words are let go. `None` when
    /// there is nothing new to ask.
    pub(crate) fn ask(
        &mut self,
        words: &[Needle],
        text: Option<u64>,
        messages: impl IntoIterator<Item = MessageId>,
    ) -> Option<ExcerptRequest> {
        if self.words != words {
            self.words = words.to_vec();
            self.excerpts.clear();
        }
        let mut asked = Vec::new();
        for message in messages {
            match self.excerpts.entry(message) {
                Entry::Vacant(entry) => drop(entry.insert(Excerpt::Asked)),
                Entry::Occupied(mut entry) => match entry.get_mut() {
                    Excerpt::Nothing(looked) if *looked != text => *looked = text,
                    _ => continue,
                },
            }
            asked.push(message);
        }
        (!asked.is_empty()).then(|| ExcerptRequest { words: words.to_vec(), messages: asked, text })
    }

    /// Takes in what was cut for `request`, an excerpt or `None` for each of its messages. False
    /// when it is around words no longer looked for, and is let go.
    pub(crate) fn cut(&mut self, request: ExcerptRequest, cut: Vec<Option<String>>) -> bool {
        if request.words != self.words {
            return false;
        }
        let cut = cut.into_iter().map(|cut| cut.map_or(Excerpt::Nothing(request.text), Excerpt::Cut));
        self.excerpts.extend(request.messages.into_iter().zip(cut));
        true
    }

    /// What has come of `message`'s excerpt around `words`; there is none to come around no words.
    pub(crate) fn get(&self, words: &[Needle], message: MessageId) -> Round<'_> {
        if words.is_empty() {
            return Round::Nothing;
        }
        match self.excerpts.get(&message).filter(|_| self.words == words) {
            None | Some(Excerpt::Asked) => Round::Coming,
            Some(Excerpt::Cut(excerpt)) => Round::Words(excerpt),
            Some(Excerpt::Nothing(_)) => Round::Nothing,
        }
    }

    /// Whether every excerpt asked for has been cut.
    pub(crate) fn is_settled(&self) -> bool {
        !self.excerpts.values().any(|excerpt| matches!(excerpt, Excerpt::Asked))
    }
}

#[cfg(test)]
mod tests;
