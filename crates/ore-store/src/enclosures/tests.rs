use ore_core::Enclosed;

use super::*;

fn enclosure(html: Option<&str>) -> Enclosure {
    Enclosure {
        kind: Enclosed::Forward,
        head: "---------- Forwarded message ----------\nFrom: Ploy <ploy@x.com>".to_owned(),
        said: "Lunch?\n\\ on Friday".to_owned(),
        html: html.map(str::to_owned),
        images: Vec::new(),
    }
}

#[test]
fn an_enclosure_reads_back_as_written_with_or_without_html() {
    for html in [Some("<p>Lunch?</p>\n"), Some(""), None] {
        let written = enclosure(html);
        assert_eq!(read(column(Some(&written))).unwrap(), Some(written));
    }
    assert_eq!(column(None), None);
    assert_eq!(read(None).unwrap(), None);
}

#[test]
fn an_enclosure_holding_what_no_ore_writes_is_refused() {
    for column in [list(&["forward".to_owned()]), list(&["letter".to_owned(), String::new(), String::new()])] {
        assert!(matches!(read(Some(column)), Err(Error::Corrupt(_))));
    }
    let five: Vec<String> = ["quote", "", "", "", ""].map(str::to_owned).to_vec();
    assert!(matches!(read(Some(list(&five))), Err(Error::Corrupt(_))));
}
