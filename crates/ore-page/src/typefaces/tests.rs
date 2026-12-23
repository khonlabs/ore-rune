use super::as_rune_names;

#[test]
fn a_pages_typefaces_are_named_as_far_as_the_readers_own() {
    let named = |list: &str| as_rune_names(list, false);
    assert_eq!(named("Exo 2, Helvetica Neue, sans-serif").as_deref(), Some("\"Exo 2\", \"Helvetica Neue\""));
    assert_eq!(named("Verdana, sans-serif").as_deref(), Some("Verdana"));
    // The computer's own typeface is what the reader's is.
    for list in ["-apple-system, BlinkMacSystemFont, Segoe UI, Roboto", "system-ui", "sans-serif, Arial", ""] {
        assert_eq!(named(list), None, "{list}");
    }
}

#[test]
fn a_typeface_this_computer_lacks_gives_way_to_one_as_wide() {
    let named = |list: &str| as_rune_names(list, false).unwrap_or_default();
    assert_eq!(named("arial, sans-serif"), r#""arial", "Liberation Sans", "Arimo""#);
    assert_eq!(named("Palatino, fantasy"), "Palatino");
    // A kind is those that are it.
    assert_eq!(
        named("Georgia, serif"),
        r#""Georgia", "Gelasio", "Times New Roman", "Times", "Liberation Serif", "Tinos", "Noto Serif", "DejaVu Serif""#
    );
    // Each once, where it comes first.
    assert_eq!(named("Helvetica, Arial"), r#""Helvetica", "Arial", "Liberation Sans", "Arimo", "Nimbus Sans""#);
}

#[test]
fn code_is_in_the_readers_own_typeface_for_it_where_the_pages_are_missing() {
    let named = |list: &str| as_rune_names(list, true);
    assert_eq!(named("Menlo, Consolas, monospace").as_deref(), Some(r#""Menlo", "Consolas", monospace"#));
    assert_eq!(named("Monaco").as_deref(), Some(r#""Monaco", monospace"#));
    assert_eq!(named("ui-monospace, Menlo, monospace"), None);
}
