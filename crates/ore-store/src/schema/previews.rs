//! The previews of mail kept before Ore left out what newsletters pad theirs with.

use rusqlite::{Connection, params};

use crate::{Error, rows};

/// Takes out of each message's preview the characters no one sees that newsletters pad theirs with: Ore
/// kept them up to 0.38.3, and a message's preview is made only once. Search reads the same words in it as
/// before.
pub(super) fn take_out_padding(connection: &Connection) -> Result<(), Error> {
    let mut padded = Vec::new();
    rows::each(connection, "SELECT id, preview FROM message", |row| {
        if let Some(preview) = without_padding(rows::text(row, 1)?) {
            padded.push((row.get::<_, i64>(0)?, preview));
        }
        Ok(())
    })?;
    let mut update = connection.prepare("UPDATE message SET preview = ?2 WHERE id = ?1")?;
    for (id, preview) in padded {
        update.execute(params![id, preview])?;
    }
    Ok(())
}

/// `preview` without its padding, the characters no one sees standing as words of their own; `None` where
/// it holds no such character.
fn without_padding(preview: &str) -> Option<String> {
    let unseen = |c| matches!(c, '\u{AD}' | '\u{34F}' | '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FEFF}');
    if preview.is_ascii() || !preview.contains(unseen) {
        return None;
    }
    let words: Vec<&str> = preview.split_whitespace().filter(|word| !word.chars().all(unseen)).collect();
    Some(words.join(" "))
}
