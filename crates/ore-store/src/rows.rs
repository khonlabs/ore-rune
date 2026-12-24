//! Writing and reading a table's rows. Every column is written beside what it holds, so none is counted.
//! What a table holds already isn't written again: a record is saved whole whatever of it changed, and a
//! message read, say, leaves the pages its addresses are on as they were. A message new to the file is only
//! put in ([`Record`]).

use rusqlite::types::{ToSqlOutput, ValueRef};
use rusqlite::{Connection, Row, Rows, ToSql, Transaction, params_from_iter};

use crate::Error;

/// A column, and what it holds.
pub(crate) type Cell<'a> = (&'static str, &'a dyn ToSql);

/// Has the row of `table` that `key` names hold `rest`: a new one, or the one there changed where it is,
/// never deleted and made again, so what hangs off it stays.
pub(crate) fn put(connection: &Connection, table: &str, key: &[Cell<'_>], rest: &[Cell<'_>]) -> Result<(), Error> {
    let (keys, places) = (names(key).join(", "), places(key.len() + rest.len()));
    let sql = if rest.is_empty() {
        format!("INSERT INTO {table} ({keys}) VALUES ({places}) ON CONFLICT ({keys}) DO NOTHING")
    } else {
        let (held, new) = (names(rest).join(", "), names(rest).join(", excluded."));
        format!(
            "INSERT INTO {table} ({keys}, {held}) VALUES ({places})
             ON CONFLICT ({keys}) DO UPDATE SET ({held}) = (excluded.{new}) WHERE ({held}) IS NOT (excluded.{new})"
        )
    };
    connection.prepare_cached(&sql)?.execute(params_from_iter(key.iter().chain(rest).map(|(_, value)| value)))?;
    Ok(())
}

/// Takes out the rows of `table` that `key` names, with what hangs off them.
pub(crate) fn remove(connection: &Connection, table: &str, key: &[Cell<'_>]) -> Result<(), Error> {
    let named: Vec<String> = key.iter().map(|(name, _)| format!("{name} = ?")).collect();
    connection
        .prepare_cached(&format!("DELETE FROM {table} WHERE {}", named.join(" AND ")))?
        .execute(params_from_iter(key.iter().map(|(_, value)| value)))?;
    Ok(())
}

/// Has `list` be all that `table` holds of the record that `owner` names: a list inside that record, its
/// items in the order of what their `columns` hold. Whether it held anything else.
pub(crate) fn put_list<const N: usize>(
    connection: &Connection,
    table: &str,
    owner: (&'static str, i64),
    columns: [&'static str; N],
    list: &[[ValueRef<'_>; N]],
) -> Result<bool, Error> {
    let (owner, id) = owner;
    let names = columns.join(", ");
    let held = format!("SELECT {names} FROM {table} WHERE {owner} = ? ORDER BY {names}");
    match held_beside(connection.prepare_cached(&held)?.query([id])?, list)? {
        Held::Nothing => {}
        Held::List => return Ok(false),
        Held::Another => remove(connection, table, &[(owner, &id)])?,
    }
    insert_list(connection, table, (owner, id), columns, list)?;
    Ok(true)
}

/// Puts `list` into `table` as the record that `owner` names holds it, the table holding nothing of that
/// record.
fn insert_list<const N: usize>(
    connection: &Connection,
    table: &str,
    (owner, id): (&'static str, i64),
    columns: [&'static str; N],
    list: &[[ValueRef<'_>; N]],
) -> Result<(), Error> {
    if list.is_empty() {
        return Ok(());
    }
    let sql = format!("INSERT INTO {table} ({owner}, {}) VALUES ({})", columns.join(", "), places(1 + N));
    let mut insert = connection.prepare_cached(&sql)?;
    for item in list {
        let id = std::iter::once(ValueRef::Integer(id));
        insert.execute(params_from_iter(id.chain(item.iter().copied()).map(ToSqlOutput::Borrowed)))?;
    }
    Ok(())
}

/// A message as a save writes it: its row, and what hangs off that in the tables that name it `message`.
/// Nothing hangs off one new to the file, so there is nothing to look for there, or to take out.
pub(crate) struct Record<'t> {
    pub tx: &'t Transaction<'t>,
    pub id: i64,
    pub is_new: bool,
}

impl Record<'_> {
    /// Has the message's row of `table` hold `rest`.
    pub(crate) fn put(&self, table: &str, rest: &[Cell<'_>]) -> Result<(), Error> {
        put(self.tx, table, &[("message", &self.id)], rest)
    }

    /// Has `list` be all that `table` holds of the message. Whether it held anything else.
    pub(crate) fn put_list<const N: usize>(
        &self,
        table: &str,
        columns: [&'static str; N],
        list: &[[ValueRef<'_>; N]],
    ) -> Result<bool, Error> {
        let owner = ("message", self.id);
        if !self.is_new {
            return put_list(self.tx, table, owner, columns, list);
        }
        insert_list(self.tx, table, owner, columns, list)?;
        Ok(false)
    }

    /// Takes the message's rows out of `table`.
    pub(crate) fn remove(&self, table: &str) -> Result<(), Error> {
        if self.is_new { Ok(()) } else { remove(self.tx, table, &[("message", &self.id)]) }
    }
}

/// What a table holds, beside a list it is to hold.
enum Held {
    /// Nothing yet: that list is to be written.
    Nothing,
    List,
    Another,
}

fn held_beside<const N: usize>(mut held: Rows<'_>, list: &[[ValueRef<'_>; N]]) -> Result<Held, Error> {
    for (nth, item) in list.iter().enumerate() {
        let Some(row) = held.next()? else { return Ok(if nth == 0 { Held::Nothing } else { Held::Another }) };
        for (column, value) in item.iter().enumerate() {
            if row.get_ref(column)? != *value {
                return Ok(Held::Another);
            }
        }
    }
    Ok(if held.next()?.is_none() { Held::List } else { Held::Another })
}

/// What `make` makes of each row that `select` finds.
pub(crate) fn read<T>(
    connection: &Connection,
    select: &str,
    make: impl FnMut(&Row<'_>) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    connection.prepare(select)?.query_and_then([], make)?.collect()
}

/// Gives `take` each row that `select` finds, to put what it holds where that belongs.
pub(crate) fn each(
    connection: &Connection,
    select: &str,
    take: impl FnMut(&Row<'_>) -> Result<(), Error>,
) -> Result<(), Error> {
    connection.prepare(select)?.query_and_then([], take)?.collect()
}

/// What a column of text holds in `row`, as it stands there.
pub(crate) fn text<'r>(row: &'r Row<'_>, column: usize) -> Result<&'r str, Error> {
    Ok(row.get_ref(column)?.as_str().map_err(rusqlite::Error::from)?)
}

/// The names of `cells`' columns.
fn names(cells: &[Cell<'_>]) -> Vec<&'static str> {
    cells.iter().map(|(name, _)| *name).collect()
}

/// Places for `count` values in a statement.
fn places(count: usize) -> String {
    vec!["?"; count].join(", ")
}

#[cfg(test)]
mod tests;
