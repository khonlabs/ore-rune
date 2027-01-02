use super::*;

/// A table of notes, each with its lines, that counts every write to either.
fn notes() -> Connection {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(
            "CREATE TABLE note (id INTEGER PRIMARY KEY, title TEXT, size INTEGER) STRICT;
             CREATE TABLE line (note INTEGER, position INTEGER, text TEXT, PRIMARY KEY (note, position)) STRICT;",
        )
        .unwrap();
    connection
}

/// How many rows `write` wrote or took out.
fn written(connection: &Connection, write: impl FnOnce() -> Result<(), Error>) -> u64 {
    let before = connection.total_changes();
    write().unwrap();
    connection.total_changes() - before
}

#[test]
fn a_row_is_written_only_where_it_holds_something_else() {
    let db = notes();
    let note = |title: Option<&str>, size: i64| {
        written(&db, || put(&db, "note", &[("id", &7)], &[("title", &title), ("size", &size)]))
    };
    assert_eq!(note(Some("Lunch"), 1), 1, "a new one");
    assert_eq!(note(Some("Lunch"), 1), 0);
    assert_eq!(note(None, 1), 1);
    assert_eq!(note(None, 1), 0, "nothing is as good as nothing");
    assert_eq!(note(Some("Lunch"), 2), 1);
    let held: Vec<(i64, Option<String>, i64)> =
        read(&db, "SELECT id, title, size FROM note", |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).unwrap();
    assert_eq!(held, [(7, Some("Lunch".to_owned()), 2)]);

    assert_eq!(written(&db, || put(&db, "note", &[("id", &7)], &[])), 0, "a row that is but a key");
    assert_eq!(written(&db, || remove(&db, "note", &[("id", &7), ("size", &1)])), 0);
    assert_eq!(written(&db, || remove(&db, "note", &[("id", &7), ("size", &2)])), 1);
}

#[test]
fn a_statement_made_for_one_row_writes_the_rest() {
    let db = notes();
    let ready = Ready::on(&db);
    for (id, title, line) in [(1, "Lunch", "a"), (2, "Dinner", "b"), (1, "Supper", "c")] {
        ready.put("note", &[("id", &id)], &[("title", &title)]).unwrap();
        let line = [ValueRef::Integer(0), line.into()];
        ready.put_list("line", ("note", id), ["position", "text"], &[line]).unwrap();
    }
    let held: Vec<(String, String)> =
        read(&db, "SELECT title, text FROM note JOIN line ON note = id ORDER BY id", |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    assert_eq!(held, [("Supper".to_owned(), "c".to_owned()), ("Dinner".to_owned(), "b".to_owned())]);
    assert_eq!(ready.made.borrow().len(), 4, "a note put, its lines read, taken out and added");
}

#[test]
fn a_list_is_written_afresh_only_where_it_changed() {
    let db = notes();
    let lines = |note: i64, lines: &[&str]| {
        let list: Vec<_> =
            lines.iter().enumerate().map(|(nth, line)| [ValueRef::Integer(nth as i64), (*line).into()]).collect();
        let before = db.total_changes();
        let changed = put_list(&db, "line", ("note", note), ["position", "text"], &list).unwrap();
        assert_eq!(changed, db.total_changes() > before, "it says whether it wrote");
        changed
    };
    assert!(lines(1, &["a", "b"]));
    assert!(lines(2, &["c"]));
    assert!(!lines(1, &["a", "b"]));
    for other in [&["a", "x"][..], &["a"], &["a", "b", "c"], &[]] {
        assert!(lines(1, other), "{other:?}");
        assert!(!lines(1, other), "{other:?}");
        let held: Vec<String> =
            read(&db, "SELECT text FROM line WHERE note = 1 ORDER BY position", |row| Ok(row.get(0)?)).unwrap();
        assert_eq!(held, other);
    }
    assert!(!lines(2, &["c"]), "another's is its own");
}
