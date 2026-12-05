//! Excerpts of bodies for search results: where in its body each result on screen has the words
//! the search marks. Cut by the host, off the UI thread, from the text search reads; a row shows
//! its preview until its excerpt comes, and keeps it when its body doesn't hold the words.

use std::collections::HashMap;

use ore_core::MessageId;

/// Words to cut excerpts around and the messages to cut them from: what the list asks the host
/// for ([`MessageListHost::cut_excerpts`](crate::MessageListHost::cut_excerpts)), and hands back
/// with what was cut ([`excerpts_cut`](crate::excerpts_cut)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExcerptRequest {
    words: Vec<String>,
    messages: Vec<MessageId>,
}

impl ExcerptRequest {
    /// What to cut each excerpt around: from just before the first of them, as
    /// [`excerpt`](ore_core::search::excerpt) cuts it.
    pub fn words(&self) -> &[String] {
        &self.words
    }

    pub fn messages(&self) -> &[MessageId] {
        &self.messages
    }
}

/// The excerpts asked for and cut around one search's words.
#[derive(Debug, Default)]
pub(crate) struct Excerpts {
    words: Vec<String>,
    excerpts: HashMap<MessageId, Excerpt>,
}

#[derive(Debug)]
enum Excerpt {
    /// Asked of the host.
    Asked,
    /// Cut: `None` when the body doesn't hold the words.
    Cut(Option<String>),
}

impl Excerpts {
    /// Asks for the excerpts around `words` of those of `messages` not asked for yet; excerpts
    /// around other words are let go. `None` when there is nothing new to ask.
    pub(crate) fn ask(
        &mut self,
        words: &[String],
        messages: impl IntoIterator<Item = MessageId>,
    ) -> Option<ExcerptRequest> {
        if self.words != words {
            self.words = words.to_vec();
            self.excerpts.clear();
        }
        let mut asked = Vec::new();
        for message in messages {
            self.excerpts.entry(message).or_insert_with(|| {
                asked.push(message);
                Excerpt::Asked
            });
        }
        (!asked.is_empty()).then(|| ExcerptRequest { words: words.to_vec(), messages: asked })
    }

    /// Takes in what was cut for `request`, an excerpt or `None` for each of its messages. True
    /// when a row has an excerpt to show for it.
    pub(crate) fn cut(&mut self, request: ExcerptRequest, cut: Vec<Option<String>>) -> bool {
        if request.words != self.words {
            return false;
        }
        let mut shows = false;
        for (message, excerpt) in request.messages.into_iter().zip(cut) {
            shows |= excerpt.is_some();
            self.excerpts.insert(message, Excerpt::Cut(excerpt));
        }
        shows
    }

    /// `message`'s excerpt around `words`, once cut.
    pub(crate) fn get(&self, words: &[String], message: MessageId) -> Option<&str> {
        if self.words != words {
            return None;
        }
        match self.excerpts.get(&message)? {
            Excerpt::Cut(Some(excerpt)) => Some(excerpt),
            Excerpt::Cut(None) | Excerpt::Asked => None,
        }
    }

    /// Whether every excerpt asked for has been cut.
    pub(crate) fn is_settled(&self) -> bool {
        !self.excerpts.values().any(|excerpt| matches!(excerpt, Excerpt::Asked))
    }
}

#[cfg(test)]
mod tests;
