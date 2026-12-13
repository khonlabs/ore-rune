//! An account's filters and blocked addresses ([`ore_core::filter`]), kept in two columns of its
//! row: its filters as a JSON list (json.rs), its blocked addresses as a list (codec::list). A
//! filter's label is the id of its mailbox, which the account's mailboxes keep.

use ore_core::MailboxId;
use ore_core::filter::{Actions, Criteria, Filter};
use serde_json::Value;

use crate::Error;
use crate::json::{self, Fields, Object};

/// `filters` in their column.
pub(crate) fn column(filters: &[Filter]) -> String {
    json::text(&Value::Array(filters.iter().map(filter).collect()))
}

/// The filters a column holds.
pub(crate) fn read(column: &str) -> Result<Vec<Filter>, Error> {
    match json::parse(column, "list of filters")? {
        Value::Array(items) => items.iter().map(filter_of).collect(),
        _ => Err(Error::Corrupt("a list of filters that isn’t a list".into())),
    }
}

fn filter(filter: &Filter) -> Value {
    let Criteria { from, to, subject, words, without, has_attachment } = &filter.criteria;
    let Actions { skip_inbox, mark_read, star, label, delete } = &filter.actions;
    Object::new()
        .text("from", from)
        .text("to", to)
        .text("subject", subject)
        .text("words", words)
        .text("without", without)
        .flag("attachment", *has_attachment)
        .flag("skip_inbox", *skip_inbox)
        .flag("read", *mark_read)
        .flag("star", *star)
        .some("label", label.map(|label| Value::from(label.0)))
        .flag("delete", *delete)
        .done()
}

fn filter_of(value: &Value) -> Result<Filter, Error> {
    let fields = Fields::of(value, "filter")?;
    let label = fields.some("label", |label| {
        label.as_u64().map(MailboxId).ok_or_else(|| Error::Corrupt("a filter whose label can’t be read".into()))
    })?;
    Ok(Filter {
        criteria: Criteria {
            from: fields.text("from")?,
            to: fields.text("to")?,
            subject: fields.text("subject")?,
            words: fields.text("words")?,
            without: fields.text("without")?,
            has_attachment: fields.flag("attachment")?,
        },
        actions: Actions {
            skip_inbox: fields.flag("skip_inbox")?,
            mark_read: fields.flag("read")?,
            star: fields.flag("star")?,
            label,
            delete: fields.flag("delete")?,
        },
    })
}

#[cfg(test)]
mod tests;
