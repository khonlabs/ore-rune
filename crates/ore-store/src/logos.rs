//! What Ore learned of web domains' logos ([`ore_core::avatar`]), kept beside the mail so a later
//! run doesn't ask the web again: each domain's picture, or that it has none Ore can use, and when
//! the web was last asked.

use ore_core::avatar::Kept;
use rusqlite::{Connection, OptionalExtension};

use crate::Error;
use crate::codec::{micros, timestamp};
use crate::rows::{Bytes, put};

/// What was learned of `domain`'s logo; none when nothing was.
pub(crate) fn recall(connection: &Connection, domain: &str) -> Result<Option<Kept>, Error> {
    let row = connection
        .query_row("SELECT image, checked FROM logo WHERE domain = ?1", [domain], |row| {
            Ok((row.get::<_, Option<Bytes>>(0)?, row.get::<_, i64>(1)?))
        })
        .optional()?;
    row.map(|(image, checked)| Ok(Kept { logo: image.map(|Bytes(image)| image), checked: timestamp(checked)? }))
        .transpose()
}

/// Keeps `kept` as what was learned of `domain`'s logo, in place of what was.
pub(crate) fn keep(connection: &Connection, domain: &str, kept: &Kept) -> Result<(), Error> {
    put(
        connection,
        "logo",
        &[("domain", &domain)],
        &[("image", &kept.logo.as_deref()), ("checked", &micros(kept.checked))],
    )
}

/// Forgets every logo.
pub(crate) fn clear(connection: &Connection) -> Result<(), Error> {
    connection.execute("DELETE FROM logo", [])?;
    Ok(())
}

#[cfg(test)]
mod tests;
