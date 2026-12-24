//! What the list searches for, as an explicit state machine.
//!
//! The field's text is parsed as the person types. The words a query looks for in bodies are
//! found by the host, off the UI thread ([`BodySearch`]), and the list moves on to a query's
//! results only once they are all in: until then it keeps showing what it showed. So the list
//! changes once per query, never first without the matches in bodies and then with them.
//!
//! Bodies are found as the store's text stood when they were asked for (its
//! [`text_revision`](ore_core::MailStore::text_revision)). When that changes, new mail or a body
//! that came, they are found again; the results stand meanwhile.

use std::cell::RefCell;
use std::mem;
use std::rc::Rc;

use ore_core::search::{BodyHits, Field, Needle};
use ore_core::server_search::ServerHits;
use ore_core::{MailStore, MessageId, Scope, SearchQuery};
use ore_ui::format;

/// What the list searches for, and how far finding its words in bodies has got.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Search {
    /// No search: the list shows the open scope.
    #[default]
    Off,
    /// The host is finding `asked`'s words in bodies. Until they are found, the list shows
    /// `shown`, what it showed before: the open scope when `None`.
    Finding { query: Rc<SearchQuery>, asked: BodySearch, shown: Option<Found> },
    /// The list shows what this finds.
    Found(Found),
}

/// A query with every body that holds its words: a search the list can show the results of.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Found {
    pub(crate) query: Rc<SearchQuery>,
    pub(crate) hits: Rc<BodyHits>,
    /// The store's text revision the bodies were found at: mail that came after may hold the
    /// words too. `None` when the query looks for nothing in bodies, so no change adds to them.
    pub(crate) found_at: Option<u64>,
    /// The words each part of a row marks.
    pub(crate) marks: Rc<Marks>,
}

/// The words a result marks as matched, part by part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Marks {
    pub(crate) sender: Vec<Needle>,
    pub(crate) subject: Vec<Needle>,
    /// In the preview, or the excerpt of the body.
    pub(crate) body: Vec<Needle>,
    /// In what a file is called.
    pub(crate) files: Vec<Needle>,
}

impl Marks {
    fn of(query: &SearchQuery) -> Self {
        Self {
            sender: query.shown_words(Field::From),
            subject: query.shown_words(Field::Subject),
            body: query.shown_words(Field::Any),
            files: query.shown_words(Field::Filename),
        }
    }
}

/// Words to find in bodies, as the store's text stands: what the list asks the host to
/// find ([`MessageListHost::find_in_bodies`](crate::MessageListHost::find_in_bodies)), and
/// hands back with what was found ([`found`](crate::found)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodySearch {
    needles: Vec<Needle>,
    text_revision: u64,
}

impl BodySearch {
    /// The words and phrases to find, as [`BodyHits`] holds them.
    pub fn needles(&self) -> &[Needle] {
        &self.needles
    }
}

/// What happened.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Event {
    /// The field holds `query` now, the store's text at `text_revision`. An empty query ends
    /// the search.
    Typed { query: SearchQuery, text_revision: u64 },
    /// The host found the bodies holding what `asked` looks for.
    Found { asked: BodySearch, hits: BodyHits },
    /// The store's text stands at `text_revision` now.
    Changed { text_revision: u64 },
}

/// What the host does next.
#[must_use]
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Effect {
    None,
    Find(BodySearch),
}

impl Search {
    /// The search whose results the list shows, if any.
    pub(crate) fn shown(&self) -> Option<&Found> {
        match self {
            Self::Off => None,
            Self::Finding { shown, .. } => shown.as_ref(),
            Self::Found(found) => Some(found),
        }
    }

    /// What the field asks for, whether or not its results are shown yet.
    pub(crate) fn query(&self) -> Option<&SearchQuery> {
        match self {
            Self::Off => None,
            Self::Finding { query, .. } | Self::Found(Found { query, .. }) => Some(query),
        }
    }

    /// Whether bodies are being found.
    pub(crate) fn is_finding(&self) -> bool {
        matches!(self, Self::Finding { .. })
    }
}

/// What the last searches found in the store alone, each fewer than the one before it, which it was typed on
/// from ([`SearchQuery::narrows`]). The next looks among what the last that it narrows found, as each letter
/// of a word but its first does, and as taking one back does, so years of mail needn't be read again for it.
#[derive(Default)]
pub(crate) struct Trail(RefCell<Vec<Results>>);

struct Results {
    query: Rc<SearchQuery>,
    found_at: Option<u64>,
    area: Scope,
    /// The store's revision they were found at.
    revision: u64,
    messages: Vec<MessageId>,
}

impl Trail {
    /// What `search` finds in `area` of `store`, with what the `servers` found, once they were asked.
    pub(crate) fn find(
        &self,
        search: &Found,
        area: Scope,
        store: &MailStore,
        servers: Option<ServerHits<'_>>,
    ) -> Vec<MessageId> {
        let Found { query, hits, found_at, .. } = search;
        let look_among = |messages: &[MessageId], servers| {
            store.search_among(messages, query, format::now(), &format::zone(), &**hits, servers)
        };
        if let Some(servers) = servers {
            return look_among(&store.looked_in(query, area), servers);
        }
        let holds_all = |last: &Results| {
            let same_bodies = last.found_at.is_none() || last.found_at == *found_at;
            (last.area, last.revision) == (area, store.revision()) && same_bodies && query.narrows(&last.query)
        };
        let mut trail = self.0.borrow_mut();
        while trail.pop_if(|last| !holds_all(last)).is_some() {}
        let last = trail.last();
        let messages = match last {
            Some(last) => look_among(&last.messages, ServerHits::default()),
            None => look_among(&store.looked_in(query, area), ServerHits::default()),
        };
        if last.is_none_or(|last| messages.len() < last.messages.len()) {
            let (query, found_at, revision) = (query.clone(), *found_at, store.revision());
            trail.push(Results { query, found_at, area, revision, messages: messages.clone() });
        }
        messages
    }
}

/// Moves `search` on by `event`, saying what the host must find.
pub(crate) fn step(search: &mut Search, event: Event) -> Effect {
    let (next, effect) = match (mem::take(search), event) {
        (_, Event::Typed { query, .. }) if query.is_empty() => (Search::Off, Effect::None),
        (current, Event::Typed { query, .. }) if current.query() == Some(&query) => (current, Effect::None),
        (current, Event::Typed { query, text_revision }) => {
            let shown = match current {
                Search::Off => None,
                Search::Finding { shown, .. } => shown,
                Search::Found(found) => Some(found),
            };
            ask(Rc::new(query), text_revision, shown)
        }
        (Search::Finding { query, asked, .. }, Event::Found { asked: answered, hits }) if answered == asked => {
            let marks = Rc::new(Marks::of(&query));
            let found_at = Some(asked.text_revision);
            (Search::Found(Found { query, hits: Rc::new(hits), found_at, marks }), Effect::None)
        }
        (Search::Finding { query, asked, shown }, Event::Changed { text_revision })
            if asked.text_revision != text_revision =>
        {
            ask(query, text_revision, shown)
        }
        (Search::Found(found), Event::Changed { text_revision })
            if found.found_at.is_some_and(|found_at| found_at != text_revision) =>
        {
            ask(found.query.clone(), text_revision, Some(found))
        }
        (unchanged, _) => (unchanged, Effect::None),
    };
    *search = next;
    effect
}

/// The search for `query` as the store's text stands at `text_revision`, `shown` standing until
/// its bodies are found. A query that looks for nothing in bodies needs none found: its results
/// show at once.
fn ask(query: Rc<SearchQuery>, text_revision: u64, shown: Option<Found>) -> (Search, Effect) {
    let needles = query.body_needles();
    if needles.is_empty() {
        let marks = Rc::new(Marks::of(&query));
        return (Search::Found(Found { query, hits: Rc::default(), found_at: None, marks }), Effect::None);
    }
    let asked = BodySearch { needles, text_revision };
    (Search::Finding { query, asked: asked.clone(), shown }, Effect::Find(asked))
}

#[cfg(test)]
mod tests;
