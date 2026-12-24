use super::*;

#[test]
fn rules_reach_only_into_the_page() {
    for (selectors, inside) in [
        ("p", ".page p"),
        ("a:hover, .btn > td", ".page a:hover, .page .btn > td"),
        ("html, BODY", ".page, .page > div"),
        ("body.dark a", ".page > div.dark a"),
        ("html body > table", ".page > div > table"),
        ("html > body[dir=rtl] p", ".page > div[dir=rtl] p"),
        ("html p", ".page p"),
        (":root", ".page"),
        ("#outlook a", ".page #outlook a"),
        ("*", ".page *"),
        (".bodycopy, body-copy", ".page .bodycopy, .page body-copy"),
        ("a[title='x, y > z']:not(.b, .c)", ".page a[title='x, y > z']:not(.b, .c)"),
        ("p,", ".page p"),
        ("html.ios p, td", ".page td"),
        ("html.ios", ""),
        ("body + div, body ~ p", ".page > div + div, .page > div ~ p"),
        ("html + div, :root ~ *, ~ p, + p, html > ~ p", ""),
        (",", ""),
    ] {
        assert_eq!(scoped(selectors, "page"), inside, "{selectors}");
    }
}
