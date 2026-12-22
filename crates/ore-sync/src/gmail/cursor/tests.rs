use super::*;

#[test]
fn a_cursor_reads_what_it_writes_and_nothing_else() {
    let first = Cursor {
        history: 412,
        back: Some(1_796_600_000_123),
        left: Left::First(50),
        sorted: true,
        failing: Vec::new(),
    };
    let failing = [("18a", false), ("18b", true)].map(|(id, came)| Failing { id: id.to_owned(), came }).to_vec();
    let written = [
        (first.clone(), "gmail2:412:1796600000123:50"),
        (Cursor { back: None, left: Left::Nothing, ..first.clone() }, "gmail2:412:-:0"),
        (Cursor { sorted: false, ..first.clone() }, "gmail1:412:1796600000123:50"),
        (Cursor { left: Left::Gap(None), ..first.clone() }, "gmail2:412:1796600000123:gap@-"),
        (Cursor { left: Left::Gap(Some(-5)), ..first.clone() }, "gmail2:412:1796600000123:gap@-5"),
        (Cursor { left: Left::Nothing, failing, ..first }, "gmail2:412:1796600000123:0:18a,+18b"),
    ];
    for (cursor, text) in written {
        assert_eq!(cursor.write().as_str(), text);
        assert_eq!(Cursor::of(&SyncCursor::new(text)), Some(cursor), "{text}");
    }
    for foreign in ["imap1:3:4", "gmail2:x:-:0", "gmail2:1:-:0:a:extra", "gmail2:1:-", "gmail2:1:-:hole@-"] {
        assert_eq!(Cursor::of(&SyncCursor::new(foreign)), None, "{foreign}");
    }
}
