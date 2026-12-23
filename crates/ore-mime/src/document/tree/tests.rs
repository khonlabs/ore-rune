//! The tree is the one a browser builds: each page here is written the way mail is that browsers
//! repair, and reads back as their tree, outlined as `name(children)` with text in quotes.

use super::{Content, Enter, Reader, Tag, Tree};

/// The body of `html` as a browser builds it, outlined.
fn outline(html: &str) -> String {
    outline_past(html, &[])
}

/// As [`outline`], reading past the elements named in `past` and everything in them.
fn outline_past(html: &str, past: &[&str]) -> String {
    struct Outline<'p> {
        written: String,
        /// Whether each element read into is the first thing in the one around it.
        firsts: Vec<bool>,
        past: &'p [&'p str],
    }
    impl Outline<'_> {
        fn separate(&mut self) {
            if let Some(first) = self.firsts.last_mut()
                && !std::mem::replace(first, false)
            {
                self.written.push(' ');
            }
        }
    }
    impl Reader<'_> for Outline<'_> {
        fn start(&mut self, tag: &Tag, _: Content) -> Enter {
            if self.past.contains(&tag.name.as_str()) {
                return Enter::Past;
            }
            self.separate();
            self.written.push_str(&tag.name);
            self.written.push('(');
            self.firsts.push(true);
            Enter::Into
        }

        fn end(&mut self) {
            self.firsts.pop();
            self.written.push(')');
        }

        fn text(&mut self, text: &str) {
            self.separate();
            self.written.push_str(&format!("{text:?}"));
        }
    }
    let mut reader = Outline { written: String::new(), firsts: vec![true], past };
    Tree::parse(html).read(&mut reader);
    // The body and what it holds, inside the page's `html(…)`.
    let body = reader.written.find("body(").expect("every page has a body");
    reader.written[body..reader.written.len() - 1].to_owned()
}

#[test]
fn a_link_in_a_cell_of_a_table_inside_a_link_stays_in_its_cell() {
    // A button as LinkedIn writes one: a link around a table whose cell holds a link of its own.
    let html = r#"<a href="https://a.example"><table><tr><td><a href="https://b.example">View jobs</a></td></tr></table></a><p>after</p>"#;
    assert_eq!(outline(html), r#"body(a(table(tbody(tr(td(a("View jobs")))))) p("after"))"#);
}

#[test]
fn a_link_started_inside_another_ends_it_outside_any_table() {
    assert_eq!(
        outline(r#"<a href="https://a.example">one<a href="https://b.example">two</a>"#),
        r#"body(a("one") a("two"))"#
    );
}

#[test]
fn the_rows_and_body_a_table_leaves_out_are_made() {
    assert_eq!(outline("<table><td>one<td>two</table>"), r#"body(table(tbody(tr(td("one") td("two")))))"#);
}

#[test]
fn what_a_table_holds_outside_its_cells_goes_before_it() {
    assert_eq!(outline("<table>stray<tr><td>cell</td></tr></table>"), r#"body("stray" table(tbody(tr(td("cell")))))"#);
}

#[test]
fn an_end_tag_closes_nothing_outside_the_cell_it_is_in() {
    let html = "<div><table><tr><td></div>inside</td></tr></table>after</div>";
    assert_eq!(outline(html), r#"body(div(table(tbody(tr(td("inside")))) "after"))"#);
}

#[test]
fn misnested_emphasis_is_mended() {
    assert_eq!(outline("<b>1<i>2</b>3</i>"), r#"body(b("1" i("2")) i("3"))"#);
}

#[test]
fn text_is_decoded_and_a_preformatted_first_line_break_dropped() {
    assert_eq!(outline("a &amp; b&nbsp;c<pre>\nkept\n</pre>"), "body(\"a & b\\u{a0}c\" pre(\"kept\\n\"))");
}

#[test]
fn what_a_reader_goes_past_it_never_hears_of() {
    assert_eq!(outline_past("<div>hidden <b>all</b></div><p>shown</p>", &["div"]), r#"body(p("shown"))"#);
    // A template's contents are never among the page's elements.
    assert_eq!(outline("<p>now</p><template><p>later</p></template>"), r#"body(p("now") template())"#);
}

#[test]
fn an_element_holds_words_alone_when_all_inside_it_marks_words() {
    struct Holds(Vec<String>);
    impl Reader<'_> for Holds {
        fn start(&mut self, tag: &Tag, content: Content) -> Enter {
            if content == Content::Words {
                self.0.push(tag.name.clone());
            }
            Enter::Into
        }
        fn end(&mut self) {}
        fn text(&mut self, _: &str) {}
    }
    let mut holds = Holds(Vec::new());
    let page = "<a href=x><b>Help</b><br>now</a><span><img src=y></span><font><div>z</div></font><em></em>";
    Tree::parse(page).read(&mut holds);
    assert_eq!(holds.0, ["a", "b", "br", "em"]);
}

#[test]
fn style_sheets_and_meta_tags_are_found_wherever_they_are() {
    let tree = Tree::parse(
        r#"<style>a {}</style><p>x</p><style media=" print ">b {}</style><style media="">c {}</style>
            <meta name="color-scheme" content="dark">"#,
    );
    let sheets: Vec<(Option<&str>, String)> = tree.sheets().collect();
    let sheets: Vec<(Option<&str>, &str)> = sheets.iter().map(|(media, text)| (*media, text.as_str())).collect();
    assert_eq!(sheets, [(None, "a {}"), (Some("print"), "b {}"), (None, "c {}")]);
    let meta = tree.elements("meta").next().map(|(tag, _)| tag.attribute("content").map(str::to_owned));
    assert_eq!(meta, Some(Some("dark".to_owned())));
}

#[test]
fn a_page_nested_deeper_than_mail_goes_is_read_as_deep_as_mail_goes() {
    struct Count {
        started: usize,
        ended: usize,
        text: String,
    }
    impl Reader<'_> for Count {
        fn start(&mut self, _: &Tag, _: Content) -> Enter {
            self.started += 1;
            Enter::Into
        }
        fn end(&mut self) {
            self.ended += 1;
        }
        fn text(&mut self, text: &str) {
            self.text.push_str(text);
        }
    }
    let html = "shown".to_owned() + &"<span>".repeat(200_000) + "too deep";
    let mut count = Count { started: 0, ended: 0, text: String::new() };
    Tree::parse(&html).read(&mut count);
    assert_eq!(count.started, count.ended, "every element read into ends");
    assert!(count.started <= super::MAX_OPEN + super::READ_AT_ONCE / 3, "{} elements", count.started);
    assert_eq!(count.text, "shown", "what comes before the bound is read; nothing past it");
    // Mail nested as deep as mail goes is read whole.
    let html = "<div>".repeat(200) + "deepest" + &"</div>".repeat(200) + "after";
    let mut count = Count { started: 0, ended: 0, text: String::new() };
    Tree::parse(&html).read(&mut count);
    assert_eq!(count.text, "deepestafter");
}

#[test]
fn a_table_ends_the_paragraph_before_it_whatever_the_pages_doctype() {
    let old = "<!DOCTYPE html PUBLIC \"-//W3C//DTD HTML 3.2//EN\">";
    for doctype in ["", "<!doctype html>", old] {
        let tree = Tree::parse(&format!("{doctype}<p>a<table><tr><td>b</table>"));
        let paragraphs: Vec<String> = tree.elements("p").map(|(_, text)| text).collect();
        assert_eq!(paragraphs, ["a"], "{doctype}");
    }
}
