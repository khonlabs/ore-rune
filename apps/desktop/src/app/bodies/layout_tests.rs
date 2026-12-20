//! The designed pages in `designed/`, as each layout would show them: Ore's drawing of each comes
//! near nothing, so they stay drawn when the layout is left to Ore; and each made safe for a web
//! view keeps every word Ore draws of it, its pictures at the addresses Ore serves them from.

use ore_core::document::{ColorScheme, Layout, LayoutChoice, SourceId, plain};
use ore_mime::document::{from_html, original};

const PAGES: [(&str, &str); 10] = [
    ("account-alert", include_str!("designed/account-alert.html")),
    ("banner", include_str!("designed/banner.html")),
    ("ci-run", include_str!("designed/ci-run.html")),
    ("job-alert", include_str!("designed/job-alert.html")),
    ("newsletter", include_str!("designed/newsletter.html")),
    ("outlook", include_str!("designed/outlook.html")),
    ("receipt", include_str!("designed/receipt.html")),
    ("report", include_str!("designed/report.html")),
    ("sign-in-code", include_str!("designed/sign-in-code.html")),
    ("thai-invoice", include_str!("designed/thai-invoice.html")),
];

/// Where these tests serve picture `id`.
fn address(id: SourceId) -> String {
    format!("ore-mail:picture/{}", id.0)
}

#[test]
fn every_designed_page_ore_draws_well_stays_drawn_when_left_to_ore() {
    for (name, html) in PAGES {
        let document = from_html(html);
        assert!(document.approximations().is_empty(), "{name}: {:?}", document.approximations());
        assert_eq!(LayoutChoice::Automatic.layout(&document), Layout::Drawn, "{name}");
    }
}

#[test]
fn every_designed_page_made_safe_keeps_its_words_and_its_pictures_at_their_addresses() {
    for (name, html) in PAGES {
        let document = from_html(html);
        let page = original(html, ColorScheme::Light, document.sources(), address);
        assert!(page.sources.starts_with(document.sources()), "{name}: the drawing's pictures first");
        let all = format!("{}{}", page.styles, page.body);
        // In a sheet `url("…")`, in a `style` attribute its quotes escaped.
        for (at, given) in [("src=\"", ["ore-mail:"; 2]), ("url(", ["\"ore-mail:", "&quot;ore-mail:"])] {
            for after in all.split(at).skip(1) {
                let addressed = given.iter().any(|given| after.starts_with(given));
                assert!(addressed, "{name}: {at}{}", after.chars().take(60).collect::<String>());
            }
        }
        // The drawing runs together words the page sets in elements side by side, so they are
        // looked for in the page's text run together; a picture's words, in its `alt`.
        let shown = text(&page.body);
        let alts = page.body.split("alt=\"").skip(1).filter_map(|after| after.split('"').next());
        let text: String = alts.chain([shown.as_str()]).flat_map(str::split_whitespace).collect();
        let words = plain(&document.blocks);
        for word in words.split_whitespace().filter(|word| word.chars().all(char::is_alphanumeric)) {
            assert!(text.contains(word), "{name}: {word:?} drawn but not on the page");
        }
    }
}

/// The text of `html` written as the sanitizer writes it: everything outside its tags.
fn text(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    text
}
