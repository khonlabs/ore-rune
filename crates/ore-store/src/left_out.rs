//! What a draft goes without ([`LeftOut`]), kept in one column of the draft's or the outbox message's row:
//! nothing when it lacks nothing, else a list ([`list`]) of what it does, each by a tag and a file by its
//! name after it.

use ore_core::{LeftOut, Missing};

use crate::Error;
use crate::codec::{items, list};

/// What the message it forwards says.
const TEXT: &str = "text";
/// That message's files, all of them, their names unknown.
const FILES: &str = "files";
/// What comes before the name of one file.
const FILE: &str = "file:";

/// `left_out` in its column; `None` when that is nothing.
pub(crate) fn column(left_out: &LeftOut) -> Option<String> {
    let mut lacked = Vec::new();
    lacked.extend(left_out.text.then(|| TEXT.to_owned()));
    match &left_out.files {
        Missing::Nothing => {}
        Missing::Named(names) => lacked.extend(names.iter().map(|name| format!("{FILE}{name}"))),
        Missing::Unnamed => lacked.push(FILES.to_owned()),
    }
    (!lacked.is_empty()).then(|| list(&lacked))
}

/// What [`column`] wrote, read back.
pub(crate) fn read(column: Option<String>) -> Result<LeftOut, Error> {
    let mut left_out = LeftOut::default();
    for lacked in items::<String>(column.as_deref().unwrap_or_default())? {
        match lacked.strip_prefix(FILE) {
            Some(name) => left_out.files = left_out.files.and(vec![name.to_owned()]),
            None if lacked == TEXT => left_out.text = true,
            None if lacked == FILES => left_out.files = Missing::Unnamed,
            None => return Err(Error::Corrupt(format!("a draft that lacks “{lacked}”"))),
        }
    }
    Ok(left_out)
}

#[cfg(test)]
mod tests;
