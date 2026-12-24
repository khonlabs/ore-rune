//! The categories of mail kept before messages had one, guessed from what was kept of each.

use ore_core::{Address, Category, Traits};
use rusqlite::{Connection, params};

use crate::codec::{Field, Tagged};
use crate::{Error, rows};

/// Gives each message Ore's guess at its category, from who sent it about what, and whether its body
/// said how to leave its list.
pub(super) fn guess_all(connection: &Connection) -> Result<(), Error> {
    let mut statement = connection.prepare(
        "SELECT message.id, message.subject, address.name, address.email, body.unsubscribe IS NOT NULL
         FROM message
         LEFT JOIN address ON address.message = message.id AND address.field = ?1 AND address.position = 0
         LEFT JOIN body ON body.message = message.id",
    )?;
    let mut sorted = Vec::new();
    let mut rows = statement.query([Field::From.code()])?;
    while let Some(row) = rows.next()? {
        let from = Address {
            name: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
            email: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
        };
        let traits = Traits { bulk: row.get(4)?, ..Traits::default() };
        let category = Category::guess(&from, rows::text(row, 1)?, traits);
        if category != Category::Primary {
            sorted.push((row.get::<_, i64>(0)?, category));
        }
    }
    let mut sort = connection.prepare("UPDATE message SET category = ?2 WHERE id = ?1")?;
    for (id, category) in sorted {
        sort.execute(params![id, category.tag()])?;
    }
    Ok(())
}
