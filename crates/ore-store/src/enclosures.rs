//! What answers enclose ([`Enclosure`]), kept in one column of the draft's or the outbox message's row:
//! what introduces the original and what it says. The pictures its HTML shows are rows of their own
//! ([`drafts`](crate::drafts)).

use ore_core::Enclosure;

use crate::Error;
use crate::codec::{Tagged, items, list, tagged};

/// `enclosure` in its column, without its pictures: its kind, what introduces it, what it says
/// and, when it has one, its HTML, as a list ([`list`]).
pub(crate) fn column(enclosure: Option<&Enclosure>) -> Option<String> {
    let enclosure = enclosure?;
    let mut fields = vec![enclosure.kind.tag().to_owned(), enclosure.head.clone(), enclosure.said.clone()];
    fields.extend(enclosure.html.clone());
    Some(list(&fields))
}

/// The enclosure [`column`] wrote, its pictures still to come.
pub(crate) fn read(column: Option<String>) -> Result<Option<Enclosure>, Error> {
    let Some(column) = column else { return Ok(None) };
    let mut fields = items::<String>(&column)?.into_iter();
    let (Some(kind), Some(head), Some(said)) = (fields.next(), fields.next(), fields.next()) else {
        return Err(Error::Corrupt("an enclosed message cut short".to_owned()));
    };
    let html = fields.next();
    if fields.next().is_some() {
        return Err(Error::Corrupt("an enclosed message with more than it holds".to_owned()));
    }
    Ok(Some(Enclosure { kind: tagged(&kind)?, head, said, html, images: Vec::new() }))
}

#[cfg(test)]
mod tests;
