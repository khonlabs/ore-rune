//! The designed pages Ore draws as their senders laid them out stay drawn when the layout is left
//! to Ore: reading them notes nothing their drawing only comes near.

use ore_core::document::{Layout, LayoutChoice};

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

#[test]
fn every_designed_page_ore_draws_well_stays_drawn_when_left_to_ore() {
    for (name, html) in PAGES {
        let document = ore_mime::document::from_html(html);
        assert!(document.approximations().is_empty(), "{name}: {:?}", document.approximations());
        assert_eq!(LayoutChoice::Automatic.layout(&document), Layout::Drawn, "{name}");
    }
}
