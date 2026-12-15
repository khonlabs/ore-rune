//! The senders the person sorted into a tab of the Inbox ([`ore_core::Account::sorted`]), kept in
//! a column of their account's row as a JSON list (json.rs): each sender's address and the tag of
//! its category (codec's).

use ore_core::SortedSender;
use serde_json::Value;

use crate::Error;
use crate::codec::{Tagged, tagged};
use crate::json::{self, Fields, Object};

/// `sorted` in their column.
pub(crate) fn column(sorted: &[SortedSender]) -> String {
    json::text(&Value::Array(sorted.iter().map(sender).collect()))
}

/// The senders a column holds.
pub(crate) fn read(column: &str) -> Result<Vec<SortedSender>, Error> {
    match json::parse(column, "list of sorted senders")? {
        Value::Array(items) => items.iter().map(sender_of).collect(),
        _ => Err(Error::Corrupt("a list of sorted senders that isn’t a list".into())),
    }
}

fn sender(sender: &SortedSender) -> Value {
    Object::new().text("email", &sender.email).text("category", sender.category.tag()).done()
}

fn sender_of(value: &Value) -> Result<SortedSender, Error> {
    let fields = Fields::of(value, "sorted sender")?;
    let email = fields.text("email")?;
    if email.is_empty() {
        return Err(Error::Corrupt("a sorted sender without an address".into()));
    }
    Ok(SortedSender { email, category: tagged(&fields.text("category")?)? })
}

#[cfg(test)]
mod tests;
