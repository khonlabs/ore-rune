use super::Notes;
use crate::notes::words;

/// `notes` with their words changed to each of `changes` in turn, as they are written back.
fn edited(notes: &str, changes: &[&str]) -> String {
    let mut edited = Notes::of(notes);
    for change in changes {
        edited.set_words((*change).to_owned());
        assert_eq!(edited.words(), *change);
    }
    let written = edited.write();
    let read = words(&written).replace('\u{a0}', " ");
    assert_eq!(read.trim(), edited.words().trim(), "it reads back as the person left it: {written}");
    written
}

#[test]
fn plain_notes_stay_plain() {
    assert_eq!(edited("Bring  snacks", &["Bring  snacks\nand water"]), "Bring  snacks\nand water");
    assert_eq!(edited("", &["Q&A, 5 < 6 & 7 > 6 <3"]), "Q&A, 5 < 6 & 7 > 6 <3");
}

#[test]
fn what_would_read_as_markup_is_written_so_it_reads_as_typed() {
    assert_eq!(edited("", &["Use <b> for bold"]), "Use &lt;b&gt; for bold");
    assert_eq!(edited("", &["Bob <bob@example.com>"]), "Bob &lt;bob@example.com&gt;");
    assert_eq!(edited("", &["Write &amp; for &"]), "Write &amp;amp; for &amp;");
}

#[test]
fn styles_and_links_of_the_words_left_alone_stay() {
    let notes = "<p>Agenda <b>first</b></p><p><a href=\"https://x.example/?a=1&amp;b=2\">Join <i>now</i></a></p>";
    assert_eq!(
        edited(notes, &["Agenda first\n\nJoin now\nBring snacks"]),
        "Agenda <b>first</b><br><br><a href=\"https://x.example/?a=1&amp;b=2\">Join <i>now</i></a><br>Bring snacks"
    );
    assert_eq!(
        edited(notes, &["Agenda first\n\nJoin now", "Our agenda first\n\nJoin now", "Our agenda first\n\nJoin us now"]),
        "Our agenda <b>first</b><br><br><a href=\"https://x.example/?a=1&amp;b=2\">Join us <i>now</i></a>"
    );
}

#[test]
fn what_is_typed_inside_a_style_takes_it_and_beside_it_doesnt() {
    assert_eq!(edited("<b>bold</b> x", &["bolder x"]), "bolder x".replace("bold", "<b>bold</b>"));
    assert_eq!(edited("<b>bold</b> x", &["bo-ld x"]), "<b>bo-ld</b> x");
    assert_eq!(edited("<b>bold</b> x", &["so bold x"]), "so <b>bold</b> x");
    assert_eq!(edited("<b>bold</b> x", &["ld x"]), "<b>ld</b> x");
    assert_eq!(edited("a <b>bold</b> x", &["a bo"]), "a <b>bo</b>");
    assert_eq!(edited("a <b>bold</b> x", &["a x"]), "a x");
}

#[test]
fn a_link_whose_words_now_write_another_address_out_goes_where_they_say() {
    let own = "<a href=\"https://old.example/\">https://old.example/</a>";
    assert_eq!(edited(own, &["See https://old.example/"]), format!("See {own}"));
    assert_eq!(edited(own, &["https://new.example/"]), "https://new.example/");
}

#[test]
fn lines_and_spaces_are_kept_in_html() {
    assert_eq!(
        edited("<ul><li><b>a</b><ul><li>b</li></ul></li></ul>", &["• a\n    • b\n\nc  d"]),
        "• <b>a</b><br>&nbsp;&nbsp;&nbsp;&nbsp;• b<br><br>c &nbsp;d"
    );
}

#[test]
fn any_change_reads_back_as_the_person_left_it() {
    let notes =
        "<b>วาระ</b>: <a href=\"https://x.example\">ห้อง <i>4</i></a><br>a &lt;b&gt; &amp;amp; c<ul><li>x</li></ul>";
    let texts = ["", "<", "&amp;", " ", "\n", "ก", "é", "<b>", "\n\n  ", "x"];
    let mut seed = 11_u64;
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % below
    };
    let mut kept = Notes::of(notes);
    for _ in 0..2000 {
        let mut letters: Vec<char> = kept.words().chars().collect();
        let from = next(letters.len() + 1);
        let to = (from + next(4)).min(letters.len());
        letters.splice(from..to, texts[next(texts.len())].chars());
        kept.set_words(letters.into_iter().collect());
        let lines =
            |text: &str| text.replace('\u{a0}', " ").lines().map(|line| line.trim_end().to_owned()).collect::<Vec<_>>();
        assert_eq!(lines(words(&kept.write()).trim()), lines(kept.words().trim()), "{:?}", kept.write());
        if kept.words().len() > 300 {
            kept = Notes::of(notes);
        }
    }
}
