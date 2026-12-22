//! The person's rules for an account's incoming mail, as Gmail's filters and blocked addresses
//! are: mail from a blocked address goes to Junk as it comes; mail a filter's criteria find gets
//! the filter's actions. Both are the account's, kept with it ([`crate::Account`]), and run on
//! mail as it arrives ([`crate::MailStore::apply_filters`]); a filter may also run on the mail
//! already there ([`crate::MailStore::filter_existing`]).

use crate::search::{Field, SearchQuery, Term};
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

    /// The search the criteria stand for; None when they ask nothing, as a filter must ask
    /// something.
    pub fn query(&self) -> Option<SearchQuery> {
        let mut query = SearchQuery::parse(&self.words);
        for (typed, field) in [(&self.from, Field::From), (&self.to, Field::To), (&self.subject, Field::Subject)] {
            query.clauses.extend(in_field(typed, field));
        }
        // "Doesn't have" leaves out each of its words, whichever groups they were typed in.
        let without = SearchQuery::parse(&self.without);
        query.clauses.extend(without.terms().map(|term| vec![Term { negated: !term.negated, ..term.clone() }]));
        if self.has_attachment {
            query.attachment = Some(true);
        }
        (!query.is_empty()).then_some(query)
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

/// The terms `typed` holds, each in `field`; a term typed with a field of its own keeps it.
fn in_field(typed: &str, field: Field) -> Vec<Vec<Term>> {
    let mut clauses = SearchQuery::parse(typed).clauses;
    for term in clauses.iter_mut().flatten().filter(|term| term.field == Field::Any) {
        term.field = field;
    }
    clauses
}

impl Actions {
    /// Whether it does anything at all.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The actions, in the order they are taken, for an account that keeps mail as `organization`
    /// does: what marks the mail first, then where it goes.
    pub fn taken(&self, organization: Organization) -> Vec<Action> {
        let mut actions = Vec::new();
        if self.mark_read {
            actions.push(Action::MarkRead(true));
        }
        if self.star {
            actions.push(Action::Flag(true));
        }
        if let Some(label) = self.label {
            actions.push(match organization {
                Organization::Labels => Action::Labels { add: vec![label], remove: Vec::new() },
                Organization::Folders => Action::Move { to: label, from: None },
            });
        }
        if self.delete {
            actions.push(Action::Trash);
        } else if self.skip_inbox && !(self.label.is_some() && organization == Organization::Folders) {
            // A folder moved into is out of the inbox already.
            actions.push(Action::Archive);
        }
        actions
    }

    /// What it does, in the words of Gmail's form, `label` naming the label it gives, where that is
    /// there still.
    pub fn summary(&self, label: Option<&str>) -> String {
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
        match (self.label, label) {
            (Some(_), Some(label)) => said.push(format!("Apply the label “{label}”")),
            (Some(_), None) => said.push("Apply a label that is gone".to_owned()),
            (None, _) => {}
        }
        if self.delete {
            said.push("Delete it".to_owned());
        }
        said.join(", ")
    }
}

#[cfg(test)]
mod tests;
