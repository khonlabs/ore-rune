//! The person's rules for an account's incoming mail, as Gmail's filters and blocked addresses
//! are: mail from a blocked address goes to Junk as it comes; mail a filter's criteria find gets
//! the filter's actions. Both are the account's, kept with it ([`crate::Account`]), and run on
//! mail as it arrives ([`crate::MailStore::apply_filters`]); a filter may also run on the mail
//! already there ([`crate::MailStore::filter_existing`]).

use crate::search::{Field, SearchQuery, Term, is_word_char};
use crate::{Action, MailboxId, Organization};

/// One filter: which mail, and what happens to it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Filter {
    pub criteria: Criteria,
    pub actions: Actions,
}

/// Which mail a filter finds, as Gmail's filter form asks it: each field in search words, a field
/// left empty asking nothing. `from` and `to` read every word as an address or name in that field
/// (`ploy@ore.example OR mika`), `subject` every word in the subject; `words` is any search, its
/// operators too, and `without` the words mail must not hold.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Criteria {
    pub from: String,
    pub to: String,
    pub subject: String,
    pub words: String,
    pub without: String,
    pub has_attachment: bool,
}

/// What a filter does to the mail it finds: any of them together, as Gmail's checkboxes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Actions {
    /// Out of the inbox as it comes, as Archive files it.
    pub skip_inbox: bool,
    pub mark_read: bool,
    pub star: bool,
    /// The label it gets; where mail lives in folders, the folder it is moved to.
    pub label: Option<MailboxId>,
    /// To Trash.
    pub delete: bool,
}

impl Criteria {
    /// Criteria finding mail from `email`, as "Filter messages like these" starts them.
    pub fn from(email: &str) -> Self {
        Self { from: email.to_owned(), ..Self::default() }
    }

    /// What the criteria look for, `own` being the person's addresses, for `me` to stand for; None
    /// when they ask nothing, as a filter must ask something.
    pub fn sought(&self, own: &[&str]) -> Option<Sought> {
        let read = |query: SearchQuery| {
            let mut query = query.read_by(own);
            query.clauses.iter_mut().flatten().for_each(typed_to_the_end);
            query
        };
        let mut asked = vec![SearchQuery::parse(&self.words)];
        for (typed, field) in [(&self.from, Field::From), (&self.to, Field::To), (&self.subject, Field::Subject)] {
            asked.push(in_field(typed, field));
        }
        asked.push(SearchQuery { attachment: self.has_attachment.then_some(true), ..SearchQuery::default() });
        asked.retain(|query| !query.is_empty());
        let without = SearchQuery::parse_each(&self.without).into_iter().map(|mut query| {
            // A word left out stands for itself: "plan" leaves "plans" in.
            query.clauses.iter_mut().flatten().for_each(|term| term.phrase = true);
            read(query)
        });
        let sought = Sought { without: without.collect(), asked: asked.into_iter().map(read).collect() };
        (!sought.asked.is_empty() || !sought.without.is_empty()).then_some(sought)
    }

    /// Whether they ask anything at all.
    pub fn is_empty(&self) -> bool {
        self.sought(&[]).is_none()
    }

    /// The criteria as search words, as the person reads them in the list of filters.
    pub fn summary(&self) -> String {
        let quoted = |value: &str| {
            let value = value.trim();
            if value.contains(char::is_whitespace) { format!("({value})") } else { value.to_owned() }
        };
        let mut words: Vec<String> = Vec::new();
        for (name, typed) in [("from", &self.from), ("to", &self.to), ("subject", &self.subject)] {
            if !typed.trim().is_empty() {
                words.push(format!("{name}:{}", quoted(typed)));
            }
        }
        if !self.words.trim().is_empty() {
            words.push(self.words.trim().to_owned());
        }
        if !self.without.trim().is_empty() {
            words.push(format!("-{}", quoted(&self.without)));
        }
        if self.has_attachment {
            words.push("has:attachment".to_owned());
        }
        words.join(" ")
    }
}

/// What a filter's criteria look for: mail every one of `asked` finds, and none of `without` does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sought {
    pub asked: Vec<SearchQuery>,
    pub without: Vec<SearchQuery>,
}

/// What `typed` asks, each of its words in `field`; a word typed with a field of its own keeps it.
fn in_field(typed: &str, field: Field) -> SearchQuery {
    let mut query = SearchQuery::parse(typed);
    for term in query.clauses.iter_mut().flatten().filter(|term| term.field == Field::Any) {
        term.field = field;
    }
    query
}

/// Reads `term` as one the person is done typing, where a search takes it for the start of more: an
/// address is that address and no longer one, and what is more than a word, or less, as `x` and `!!!`
/// are, stands for itself.
fn typed_to_the_end(term: &mut Term) {
    let is_who = matches!(term.field, Field::From | Field::To | Field::Cc | Field::Bcc);
    let address = term.value.trim_matches(['<', '>', ',', ';']);
    match address.split_once('@') {
        // As people are looked in, the address after the name, between the two.
        Some((name, domain)) if is_who && !domain.is_empty() => {
            term.value = if name.is_empty() { format!("{address}>") } else { format!("<{address}>") };
            term.phrase = true;
        }
        _ if term.phrase || term.field == Field::Filename => {}
        _ => {
            let word = term.value.trim_matches(|c| !is_word_char(c));
            term.phrase = word.chars().count() < 2 || !word.chars().all(is_word_char);
            if !word.is_empty() {
                term.value = word.to_owned();
            }
        }
    }
}

impl Actions {
    /// Whether it does anything at all.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What it does, in the words of Gmail's form, for an account that keeps mail as `organization`
    /// does, `label` naming the label it gives, where that is there still.
    pub fn summary(&self, organization: Organization, label: Option<&str>) -> String {
        let mut said: Vec<String> = Vec::new();
        if self.skip_inbox {
            said.push("Skip the Inbox".to_owned());
        }
        if self.mark_read {
            said.push("Mark as read".to_owned());
        }
        if self.star {
            said.push("Star it".to_owned());
        }
        if self.label.is_some() {
            said.push(match (organization, label) {
                (Organization::Labels, Some(label)) => format!("Apply the label “{label}”"),
                (Organization::Labels, None) => "Apply a label that is gone".to_owned(),
                (Organization::Folders, Some(folder)) => format!("Move to “{folder}”"),
                (Organization::Folders, None) => "Move to a folder that is gone".to_owned(),
            });
        }
        if self.delete {
            said.push("Delete it".to_owned());
        }
        said.join(", ")
    }
}

/// What `filters`, each of which found a message, do to it together, in the order it is done, for an
/// account that keeps mail as `organization` does: what marks it first, then where it goes. A label
/// `is_there` doesn't know is gone: the rest of what its filter does stands.
pub fn taken_together(
    filters: &[&Actions],
    organization: Organization,
    is_there: impl Fn(MailboxId) -> bool,
) -> Vec<Action> {
    let any = |does: fn(&Actions) -> bool| filters.iter().any(|actions| does(actions));
    let labels: Vec<MailboxId> =
        filters.iter().filter_map(|actions| actions.label).filter(|id| is_there(*id)).collect();
    let (delete, skip_inbox) = (any(|actions| actions.delete), any(|actions| actions.skip_inbox));
    let filed = match organization {
        Organization::Labels if !labels.is_empty() => Some(Action::Labels { add: labels, remove: Vec::new() }),
        // One folder holds it: the last filter's, or Trash.
        Organization::Folders if !delete => labels.last().map(|&folder| Action::Move { to: folder, from: None }),
        _ => None,
    };
    // A folder moved into is out of the inbox already.
    let is_moved = matches!(filed, Some(Action::Move { .. }));
    let leaves = if delete { Some(Action::Trash) } else { (skip_inbox && !is_moved).then_some(Action::Archive) };
    let marks = [
        any(|actions| actions.mark_read).then_some(Action::MarkRead(true)),
        any(|actions| actions.star).then_some(Action::Flag(true)),
    ];
    marks.into_iter().chain([filed, leaves]).flatten().collect()
}

#[cfg(test)]
mod tests;
