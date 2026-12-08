use super::*;

fn tokens(html: &str) -> Vec<Token<'_>> {
    Tokens::new(html).collect()
}

fn start<'a>(name: &'a str, attributes: &[(&'a str, &'a str)]) -> Token<'a> {
    Token::Start(Tag {
        name: Cow::Borrowed(name),
        attributes: attributes.iter().map(|&(k, v)| (Cow::Borrowed(k), Cow::Borrowed(v))).collect(),
    })
}

fn end(name: &str) -> Token<'_> {
    Token::End(Cow::Borrowed(name))
}

#[test]
fn reads_tags_and_text() {
    assert_eq!(
        tokens("<P Class=x>Hi <B>there</b></p>"),
        [start("p", &[("class", "x")]), Token::Text("Hi "), start("b", &[]), Token::Text("there"), end("b"), end("p")]
    );
    assert_eq!(tokens("<br/><img src=a />"), [start("br", &[]), start("img", &[("src", "a")])]);
}

#[test]
fn reads_attributes_quoted_either_way_or_not_at_all() {
    assert_eq!(
        tokens("<a href=\"x y\" title='it\"s' data-n=1 hidden CHECKED>"),
        [start("a", &[("href", "x y"), ("title", "it\"s"), ("data-n", "1"), ("hidden", ""), ("checked", "")])]
    );
    // Whitespace around `=`, a `>` inside quotes, and an empty unquoted value.
    assert_eq!(tokens("<a href = 'a>b' x=>"), [start("a", &[("href", "a>b"), ("x", "")])]);
    // Character references are decoded; the first of a repeated name wins.
    assert_eq!(
        tokens("<a href=\"?a=1&amp;b=2\" href=\"second\">"),
        [Token::Start(Tag {
            name: Cow::Borrowed("a"),
            attributes: vec![(Cow::Borrowed("href"), Cow::Owned("?a=1&b=2".into()))],
        })]
    );
}

#[test]
fn skips_comments_doctypes_and_declarations() {
    assert_eq!(
        tokens("<!DOCTYPE html><?xml version=\"1.0\"?>a<!-- x <b> -->b<!-->c<!--->d<![CDATA[e]]>f"),
        [Token::Text("a"), Token::Text("b"), Token::Text("c"), Token::Text("d"), Token::Text("f")]
    );
    // `</>` is nothing, `</ x>` a bogus comment; an end tag's attributes are ignored.
    assert_eq!(tokens("a</>b</ x>c</p class=\"y\">"), [Token::Text("a"), Token::Text("b"), Token::Text("c"), end("p")]);
}

#[test]
fn skips_elements_whose_content_is_not_markup() {
    // A style sheet's rules are kept, for the page's look; a script's and a title's are not.
    assert_eq!(
        tokens("a<script>if (a < b) document.write('</p>')</script>b<STYLE>p{}</Style >c<title>T</title>d"),
        [Token::Text("a"), Token::Text("b"), Token::Style("p{}"), Token::Text("c"), Token::Text("d")]
    );
    // `</scripts>` does not end a script.
    assert_eq!(tokens("<script></scripts>x</script>y"), [Token::Text("y")]);
    assert_eq!(tokens("<textarea><b>x</b></textarea><noscript>n</noscript>z"), [Token::Text("z")]);
    // Everything after `<plaintext>` is text.
    assert_eq!(tokens("<plaintext><b>x</b>"), [Token::Text("<b>x</b>")]);
}

#[test]
fn a_less_than_that_starts_no_tag_is_text() {
    assert_eq!(tokens("a < b <3 <"), [Token::Text("a "), Token::Text("< b "), Token::Text("<3 "), Token::Text("<")]);
    assert_eq!(tokens("x</"), [Token::Text("x"), Token::Text("</")]);
}

#[test]
fn what_never_closes_runs_to_the_end() {
    assert_eq!(tokens("a<!-- open"), [Token::Text("a")]);
    assert_eq!(tokens("a<b title=\"open"), [Token::Text("a")]);
    assert_eq!(tokens("a<b"), [Token::Text("a")]);
    assert_eq!(tokens("a<script>never"), [Token::Text("a")]);
    assert_eq!(tokens("a</b"), [Token::Text("a")]);
}

#[test]
fn hostile_markup_is_read_in_one_pass() {
    for html in [
        "<!--".repeat(250_000),
        "<a ".repeat(250_000),
        "<script>".repeat(100_000),
        "<a b='".to_owned() + &"x".repeat(1_000_000),
        "</".repeat(400_000),
        "<!".repeat(400_000),
        "<".repeat(1_000_000),
    ] {
        assert!(Tokens::new(&html).count() <= html.len());
    }
}
