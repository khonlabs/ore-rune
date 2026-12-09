//! The style text is set in, as its elements and their styles say.

use ore_core::document::{Block, Case, Px, Style, TextSize, Tracking};

use super::super::document;

/// The style `html`'s first paragraph sets each of `words` in.
fn styles_of(html: &str, words: &[&str]) -> Vec<Style> {
    let blocks = document(html).blocks;
    let [Block::Paragraph(text)] = blocks.as_slice() else { panic!("one paragraph: {blocks:?}") };
    words
        .iter()
        .map(|word| {
            let at = text.content().find(word).unwrap_or_else(|| panic!("{word} is written"));
            let styled = text.styles().iter().find(|styled| styled.range.contains(&at));
            styled.map_or_else(Style::default, |styled| styled.style)
        })
        .collect()
}

#[test]
fn letters_are_spaced_and_cased_as_the_page_says() {
    let html = concat!(
        r#"<p style="font-size:12.5px;letter-spacing:0.08em;text-transform:uppercase">Support "#,
        r#"<span style="letter-spacing:normal;text-transform:none">Center</span> "#,
        r#"<span style="letter-spacing:2px;text-transform:lowercase">HELP</span> "#,
        r#"<span style="text-transform:capitalize;letter-spacing:0">done</span> "#,
        r#"<span style="font-size:25px">Large</span></p>"#,
    );
    let [support, center, help, done, large] = styles_of(html, &["Support", "Center", "HELP", "done", "Large"])[..]
    else {
        unreachable!()
    };
    let size = Some(TextSize::Px(Px::new(12.5)));
    assert_eq!(support, Style { size, case: Some(Case::Upper), tracking: Some(Tracking::px(1.0)), ..Style::default() });
    assert_eq!(center, Style { size, ..Style::default() }, "`normal` and `none` set what the page wrote");
    assert_eq!((help.case, help.tracking), (Some(Case::Lower), Some(Tracking::px(2.0))));
    // Ore draws capitals and lower case alone, so `capitalize` leaves the words as written.
    assert_eq!((done.case, done.tracking), (None, None));
    // Room in `em` is the size of the text that set it, kept by larger text inside it, as CSS does.
    assert_eq!(large.tracking, Some(Tracking::px(1.0)));
}

#[test]
fn room_between_letters_in_the_size_of_text_the_page_left_to_the_reader_is_a_share_of_it() {
    let [spaced] = styles_of(r#"<p style="letter-spacing:0.1em">Spaced</p>"#, &["Spaced"])[..] else { unreachable!() };
    assert_eq!(spaced.tracking, Some(Tracking::em(0.1)));
}

#[test]
fn runs_the_page_keeps_on_one_line_stay_whole_and_lines_break_between_them() {
    let html = concat!(
        r#"<p>Read our <span style="white-space:nowrap">Privacy Notice</span>"#,
        r#"<span style="white-space:nowrap">Terms <b style="white-space:nowrap">of</b> Service</span> "#,
        r#"<span style="white-space:normal">today</span></p>"#,
        r#"<div style="white-space:nowrap">Signed in from a new device</div>"#,
    );
    let blocks = document(html).blocks;
    let [Block::Paragraph(footer), Block::Space(_), Block::Paragraph(signed)] = blocks.as_slice() else {
        panic!("{blocks:?}")
    };
    let runs: Vec<&str> = footer.unbroken().iter().map(|run| &footer.content()[run.clone()]).collect();
    assert_eq!(runs, ["Privacy Notice", "Terms of Service"], "one run for each, however deep");
    assert_eq!(footer.unbroken()[0].end, footer.unbroken()[1].start, "side by side, the line may break between");
    assert_eq!(signed.unbroken().iter().map(|run| run.len()).collect::<Vec<_>>(), [signed.content().len()]);
}
