use super::{Command, Piece};

/// The command's pieces, as text with each literal in `<…>`.
fn pieces(command: &Command) -> String {
    command
        .pieces()
        .iter()
        .map(|piece| match piece {
            Piece::Text(text) => String::from_utf8_lossy(text).into_owned(),
            Piece::Literal(bytes) => format!("<{}>", String::from_utf8_lossy(bytes)),
            Piece::Continuation(line) => format!("[{}]", String::from_utf8_lossy(line)),
        })
        .collect()
}

#[test]
fn arguments_follow_the_name_after_spaces() {
    let command = Command::new("UID FETCH").arg("1:4").arg("(UID FLAGS)");
    assert_eq!(pieces(&command), "UID FETCH 1:4 (UID FLAGS)");
}

#[test]
fn strings_are_quoted_with_their_quotes_and_backslashes_escaped() {
    let command = Command::new("LOGIN").string(b"me@example.com").string(br#"pa"ss\word"#);
    assert_eq!(pieces(&command), r#"LOGIN "me@example.com" "pa\"ss\\word""#);
    assert_eq!(pieces(&Command::new("LIST").string(b"").string(b"*")), r#"LIST "" "*""#);
}

#[test]
fn strings_quoting_cant_carry_go_as_literals() {
    let thai = "กล่องจดหมาย".as_bytes();
    assert_eq!(pieces(&Command::new("SELECT").string(thai)), format!("SELECT <{}>", "กล่องจดหมาย"));
    assert_eq!(pieces(&Command::new("LOGIN").string(b"a\r\nb").arg("x")), "LOGIN <a\r\nb> x");
    assert_eq!(pieces(&Command::new("X").string(b"nul\0")), "X <nul\0>");
}

#[test]
fn literals_go_as_literals_whatever_they_hold() {
    let command = Command::new("APPEND").string(b"Drafts").arg("(\\Draft)").literal(b"Subject: x\r\n\r\nHi");
    assert_eq!(pieces(&command), "APPEND \"Drafts\" (\\Draft) <Subject: x\r\n\r\nHi>");
}

#[test]
fn a_continuation_follows_the_line() {
    let command = Command::new("AUTHENTICATE PLAIN").continuation(b"dG9rZW4=");
    assert_eq!(pieces(&command), "AUTHENTICATE PLAIN[dG9rZW4=]");
}
