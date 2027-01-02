//! Writing and reading a table's rows. Every column is written beside what it holds, so none is counted.
//! What a table holds already isn't written again: a record is saved whole whatever of it changed, and a
//! message read, say, leaves the pages its addresses are on as they were. A message new to the file is only
//! put in ([`Record`]), and its rows are written by statements kept ready for all of a save ([`Ready`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use rusqlite::types::{FromSql, FromSqlResult, ToSqlOutput, ValueRef};
use rusqlite::{CachedStatement, Connection, Row, Rows, ToSql, Transaction, params_from_iter};

use crate::Error;

/// A column, and what it holds.
pub(crate) type Cell<'a> = (&'static str, &'a dyn ToSql);

/// Has the row of `table` that `key` names hold `rest`: a new one, or the one there changed where it is,
/// never deleted and made again, so what hangs off it stays.
pub(crate) fn put(
    connection: &Connection,
    table: &'static str,
    key: &[Cell<'_>],
    rest: &[Cell<'_>],
) -> Result<(), Error> {
    Ready::on(connection).put(table, key, rest)
}

/// Takes out the rows of `table` that `key` names, with what hangs off them.
pub(crate) fn remove(connection: &Connection, table: &'static str, key: &[Cell<'_>]) -> Result<(), Error> {
    Ready::on(connection).remove(table, key)
}

/// Has `list` be all that `table` holds of the record that `owner` names: a list inside that record, its
/// items in the order of what their `columns` hold. Whether it held anything else.
pub(crate) fn put_list<const N: usize>(
    connection: &Connection,
    table: &'static str,
    owner: (&'static str, i64),
    columns: [&'static str; N],
    list: &[[ValueRef<'_>; N]],
) -> Result<bool, Error> {
    Ready::on(connection).put_list(table, owner, columns, list)
}

/// The statements that write rows, each made for the first row of its kind and kept ready for the rest:
/// writing its text out for every row, to find it by that again, would be a fifth of the work of a save.
///
/// A statement is known by what it does to which table: whoever writes more than one row by the same
/// `Ready` names the same columns of a table each time.
pub(crate) struct Ready<'c> {
    connection: &'c Connection,
    made: RefCell<HashMap<(Does, &'static str), CachedStatement<'c>>>,
}

/// What a statement does to the rows of its table.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Does {
    Put,
    Remove,
    /// Reads the list a record holds.
    ReadList,
    /// Puts in an item of one.
    AddItem,
}

impl<'c> Ready<'c> {
    /// None made yet, to write into the file of `connection`.
    pub(crate) fn on(connection: &'c Connection) -> Self {
        Self { connection, made: RefCell::default() }
    }

    /// What `run` makes of the statement that `does` that to `table`, whose text is `sql`.
    fn run<T>(
        &self,
        does: Does,
        table: &'static str,
        sql: impl FnOnce() -> String,
        run: impl FnOnce(&mut CachedStatement<'c>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        match self.made.borrow_mut().entry((does, table)) {
            Entry::Occupied(mut made) => run(made.get_mut()),
            Entry::Vacant(unmade) => run(unmade.insert(self.connection.prepare_cached(&sql())?)),
        }
    }

    /// As [`put`] does.
    pub(crate) fn put(&self, table: &'static str, key: &[Cell<'_>], rest: &[Cell<'_>]) -> Result<(), Error> {
        let sql = || {
            let (keys, places) = (names(key).join(", "), places(key.len() + rest.len()));
            if rest.is_empty() {
                return format!("INSERT INTO {table} ({keys}) VALUES ({places}) ON CONFLICT ({keys}) DO NOTHING");
            }
            let (held, new) = (names(rest).join(", "), names(rest).join(", excluded."));
            format!(
                "INSERT INTO {table} ({keys}, {held}) VALUES ({places})
                 ON CONFLICT ({keys}) DO UPDATE SET ({held}) = (excluded.{new})
                 WHERE ({held}) IS NOT (excluded.{new})"
            )
        };
        self.run(Does::Put, table, sql, |put| {
            put.execute(params_from_iter(key.iter().chain(rest).map(|(_, value)| value)))?;
            Ok(())
        })
    }

    /// As [`remove`] does.
    fn remove(&self, table: &'static str, key: &[Cell<'_>]) -> Result<(), Error> {
        let sql = || {
            let named: Vec<String> = key.iter().map(|(name, _)| format!("{name} = ?")).collect();
            format!("DELETE FROM {table} WHERE {}", named.join(" AND "))
        };
        self.run(Does::Remove, table, sql, |remove| {
            remove.execute(params_from_iter(key.iter().map(|(_, value)| value)))?;
            Ok(())
        })
    }

    /// As [`put_list`] does.
    fn put_list<const N: usize>(
        &self,
        table: &'static str,
        (owner, id): (&'static str, i64),
        columns: [&'static str; N],
        list: &[[ValueRef<'_>; N]],
    ) -> Result<bool, Error> {
        let sql = || {
            let names = columns.join(", ");
            format!("SELECT {names} FROM {table} WHERE {owner} = ? ORDER BY {names}")
        };
        match self.run(Does::ReadList, table, sql, |held| held_beside(held.query([id])?, list))? {
            Held::Nothing => {}
            Held::List => return Ok(false),
            Held::Another => self.remove(table, &[(owner, &id)])?,
        }
        self.add_list(table, (owner, id), columns, list)?;
        Ok(true)
    }

    /// Puts `list` into `table` as the record that `owner` names holds it, the table holding nothing of that
    /// record.
    fn add_list<const N: usize>(
        &self,
        table: &'static str,
        (owner, id): (&'static str, i64),
        columns: [&'static str; N],
        list: &[[ValueRef<'_>; N]],
    ) -> Result<(), Error> {
        if list.is_empty() {
            return Ok(());
        }
        let sql = || format!("INSERT INTO {table} ({owner}, {}) VALUES ({})", columns.join(", "), places(1 + N));
        self.run(Does::AddItem, table, sql, |add| {
            for item in list {
                let id = std::iter::once(ValueRef::Integer(id));
                add.execute(params_from_iter(id.chain(item.iter().copied()).map(ToSqlOutput::Borrowed)))?;
            }
            Ok(())
        })
    }
}

/// A message as a save writes it: its row, and what hangs off that in the tables that name it `message`.
/// Nothing hangs off one new to the file, so there is nothing to look for there, or to take out.
pub(crate) struct Record<'r, 't> {
    pub tx: &'t Transaction<'t>,
    /// What the rows of every message of the save are written by.
    pub ready: &'r Ready<'t>,
    pub id: i64,
    pub is_new: bool,
}

impl Record<'_, '_> {
    /// Has the message's row of `table` hold `rest`.
    pub(crate) fn put(&self, table: &'static str, rest: &[Cell<'_>]) -> Result<(), Error> {
        self.ready.put(table, &[("message", &self.id)], rest)
    }

    /// Has `list` be all that `table` holds of the message. Whether it held anything else.
    pub(crate) fn put_list<const N: usize>(
        &self,
        table: &'static str,
        columns: [&'static str; N],
        list: &[[ValueRef<'_>; N]],
    ) -> Result<bool, Error> {
        let owner = ("message", self.id);
        if !self.is_new {
            return self.ready.put_list(table, owner, columns, list);
        }
        self.ready.add_list(table, owner, columns, list)?;
        Ok(false)
    }

    /// Takes the message's rows out of `table`.
    pub(crate) fn remove(&self, table: &'static str) -> Result<(), Error> {
        if self.is_new { Ok(()) } else { self.ready.remove(table, &[("message", &self.id)]) }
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

/// What a column of bytes holds, copied once into what shares them: read as a `Vec`, they would be copied
/// again from that.
pub(crate) struct Bytes(pub Arc<[u8]>);

impl FromSql for Bytes {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        value.as_blob().map(|bytes| Self(bytes.into()))
    }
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
