//! The people met in mail and on events, for suggesting whom a person means as they type part of a
//! name or an address: the guest they are inviting, say. Each is known by their address once, with
//! how often they were met and under which names.

use std::collections::HashMap;

use crate::search::{Folded, Needle, Reach, words};
use crate::{Address, is_envelope_path, single_line};

/// Where someone was met. Someone met on an event, as its guest or organizer, comes before anyone
/// met only in mail: whom a person meets with is likelier whom they mean to invite again. In mail,
/// whom the person wrote to comes before whoever only wrote to them, as Gmail suggests: a
/// newsletter that writes daily is not whom they mean.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Met {
    OnEvent,
    /// On mail the person sent, as whom it went or was copied to.
    WrittenTo,
    InMail,
}

/// Everyone met so far, each by their address.
#[derive(Clone, Debug, Default)]
pub struct People {
    /// By address, without case.
    known: HashMap<String, Known>,
}

/// Someone met, and how.
#[derive(Clone, Debug)]
struct Known {
    /// Their address, as it was first written.
    email: String,
    on_events: u32,
    written_to: u32,
    in_mail: u32,
    /// Each name they were given and how often.
    names: Vec<(String, u32)>,
}

impl Known {
    /// The name they were most often given; of those given as often, the fullest, then the first
    /// in the alphabet, so the order they were met in (mail and events are read in none) never
    /// matters. Empty when they were never given one.
    fn name(&self) -> &str {
        let best = self.names.iter().max_by(|(a, a_times), (b, b_times)| {
            a_times.cmp(b_times).then_with(|| a.chars().count().cmp(&b.chars().count())).then_with(|| b.cmp(a))
        });
        best.map_or("", |(name, _)| name)
    }

    /// Their names and address, folded as search folds text, to look for what was typed in.
    fn folded(&self) -> Folded {
        let mut text = String::new();
        for (name, _) in &self.names {
            text.push_str(name);
            text.push(' ');
        }
        text.push_str(&self.email);
        Folded::new(&text)
    }
}

impl People {
    /// Counts meeting `name` (empty when none was given) at `email`, where `met` says. An address
    /// mail couldn't go to (the group syntax's `undisclosed-recipients:;`, a stray word) is no one.
    pub fn meet(&mut self, name: &str, email: &str, met: Met) {
        let email = email.trim();
        if !email.contains('@') || !is_envelope_path(email) {
            return;
        }
        let known = self.known.entry(email.to_lowercase()).or_insert_with(|| Known {
            email: email.to_owned(),
            on_events: 0,
            written_to: 0,
            in_mail: 0,
            names: Vec::new(),
        });
        match met {
            Met::OnEvent => known.on_events += 1,
            Met::WrittenTo => known.written_to += 1,
            Met::InMail => known.in_mail += 1,
        }
        // On one line, its spaces one apart, so a name written two ways is one name.
        let name = single_line(name).split_whitespace().collect::<Vec<_>>().join(" ");
        let name = name.as_str();
        // A name that is only the address again says nothing more.
        if name.is_empty() || name.eq_ignore_ascii_case(email) {
            return;
        }
        match known.names.iter_mut().find(|(given, _)| given == name) {
            Some((_, times)) => *times += 1,
            None => known.names.push((name.to_owned(), 1)),
        }
    }

    /// Forgets everyone at an address that `is_own`: a person is never suggested to themselves.
    pub fn forget(&mut self, is_own: impl Fn(&str) -> bool) {
        self.known.retain(|_, known| !is_own(&known.email));
    }

    /// Whom `typed` could mean, `limit` at most: those with every word typed in a name they were
    /// given or their address, from where a word starts (any case, Latin accents ignored, Thai
    /// anywhere in a word, as search matches), each under the name they were most often given.
    /// Those met on more events come first, then those the person wrote to more often, then those
    /// met in more mail; then by address. Typing with no word in it means no one.
    pub fn matching(&self, typed: &str, limit: usize) -> Vec<Address> {
        let needles: Vec<Needle> = words(typed).filter_map(|word| Needle::new(word, Reach::Prefix)).collect();
        if needles.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<(&String, &Known)> = self
            .known
            .iter()
            .filter(|(_, known)| {
                let folded = known.folded();
                needles.iter().all(|needle| folded.contains(needle))
            })
            .collect();
        found.sort_by(|(a_key, a), (b_key, b)| {
            let rank = |known: &Known| (known.on_events, known.written_to, known.in_mail);
            rank(b).cmp(&rank(a)).then_with(|| a_key.cmp(b_key))
        });
        found.into_iter().take(limit).map(|(_, known)| Address::new(known.name(), known.email.clone())).collect()
    }
}

#[cfg(test)]
mod tests;
