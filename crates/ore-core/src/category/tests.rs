use super::*;

fn from(email: &str) -> Address {
    Address::new("", email)
}

fn guess(email: &str, subject: &str, traits: Traits) -> Category {
    Category::guess(&from(email), subject, traits)
}

const PLAIN: Traits = Traits { discussion: false, bulk: false, automated: false };
const BULK: Traits = Traits { bulk: true, ..PLAIN };

#[test]
fn mail_a_person_writes_stays_in_primary_whatever_it_says() {
    assert_eq!(guess("ploy@ore.example", "Lunch on Friday?", PLAIN), Category::Primary);
    assert_eq!(guess("anan@example.org", "Invoice for the March order", PLAIN), Category::Primary);
    assert_eq!(guess("mika@ore.example", "50% off at the bakery, want to go?", PLAIN), Category::Primary);
}

#[test]
fn a_social_networks_mail_is_social_from_any_of_its_domains() {
    assert_eq!(guess("notification@facebookmail.com", "Ploy commented on your photo", PLAIN), Category::Social);
    assert_eq!(guess("messages-noreply@linkedin.com", "You appeared in 9 searches", BULK), Category::Social);
    assert_eq!(guess("info@mail.instagram.com", "New login", PLAIN), Category::Social);
    // A domain that only ends in the same letters is someone else's.
    assert_eq!(guess("hello@fax.com", "Hello", PLAIN), Category::Primary);
}

#[test]
fn a_list_its_members_write_to_is_a_forum() {
    let list = Traits { discussion: true, bulk: true, ..PLAIN };
    assert_eq!(guess("rust-users@googlegroups.com", "Re: borrow checker question", list), Category::Forums);
}

#[test]
fn a_machines_notices_are_updates() {
    assert_eq!(guess("no-reply@bank.example", "Your statement is ready", PLAIN), Category::Updates);
    assert_eq!(guess("billing@example.net", "ใบแจ้งค่าบริการประจำเดือนพฤศจิกายน", PLAIN), Category::Updates);
    assert_eq!(guess("do_not_reply@airline.example", "Check in now", PLAIN), Category::Updates);
    assert_eq!(guess("calendar@ore.example", "Invitation: Design review, Tue 10:00", PLAIN), Category::Updates);
    assert_eq!(guess("builds@ore.example", "Nightly build passed", PLAIN), Category::Updates);
    assert_eq!(guess("booking@skyair.example", "Your seat is 24A", PLAIN), Category::Updates);
    let automated = Traits { automated: true, ..PLAIN };
    assert_eq!(guess("ci@ore.example", "Nightly build passed", automated), Category::Updates);
}

#[test]
fn a_receipt_is_an_update_even_from_a_shop_that_markets() {
    assert_eq!(guess("shop@store.example", "Your order has shipped", BULK), Category::Updates);
    assert_eq!(guess("news@airline.example", "Booking confirmed: BKK to KIX", BULK), Category::Updates);
    assert_eq!(guess("deals@shop.example", "ยืนยันคำสั่งซื้อของคุณ", BULK), Category::Updates);
}

#[test]
fn offers_and_marketing_addresses_are_promotions() {
    assert_eq!(guess("deals@shop.example", "Last chance: 11.11 sale ends tonight", PLAIN), Category::Promotions);
    assert_eq!(guess("news@rust-weekly.example", "This week in Rust", PLAIN), Category::Promotions);
    assert_eq!(guess("noreply@shop.example", "20% off everything this weekend", PLAIN), Category::Promotions);
    assert_eq!(guess("hello@brand.example", "ลดราคาส่งท้ายปี", BULK), Category::Promotions);
}

#[test]
fn bulk_mail_is_a_promotion_unless_a_machine_sent_it_as_a_notice() {
    assert_eq!(guess("hello@brand.example", "Our story this month", BULK), Category::Promotions);
    assert_eq!(guess("notifications@tracker.example", "3 issues assigned to you", BULK), Category::Updates);
}

#[test]
fn offer_words_count_where_a_word_starts() {
    // "ideal" holds "deal", "wholesale" "sale": neither makes a notice an offer.
    assert_eq!(guess("alerts@homes.example", "Your ideal home alert", PLAIN), Category::Updates);
    assert_eq!(guess("alerts@market.example", "Wholesale prices moved", PLAIN), Category::Updates);
    assert_eq!(guess("alerts@market.example", "Deals for you", PLAIN), Category::Promotions);
}

#[test]
fn tabs_put_mail_of_a_category_without_one_under_primary() {
    let tabs = Tabs::NONE.with(Category::Promotions, true);
    assert!(tabs.has(Category::Primary));
    assert_eq!(tabs.tab_of(Category::Promotions), Category::Promotions);
    assert_eq!(tabs.tab_of(Category::Social), Category::Primary);
    assert_eq!(tabs.categories().collect::<Vec<_>>(), [Category::Primary, Category::Promotions]);
}

#[test]
fn without_tabs_the_inbox_is_one_list() {
    let tabs =
        Tabs::DEFAULT.with(Category::Promotions, false).with(Category::Social, false).with(Category::Updates, false);
    assert!(tabs.is_empty());
    assert!(!tabs.has(Category::Primary));
    assert_eq!(tabs.categories().count(), 0);
    // Primary is no one's to turn on alone.
    assert!(Tabs::NONE.with(Category::Primary, true).is_empty());
}

#[test]
fn tabs_are_kept_by_their_names() {
    assert_eq!(Tabs::DEFAULT.names(), ["promotions", "social", "updates"]);
    assert_eq!(Tabs::named(&Tabs::DEFAULT.names()), Tabs::DEFAULT);
    assert_eq!(Tabs::named(&["forums", "primary", "gossip"]), Tabs::NONE.with(Category::Forums, true));
    assert_eq!(Tabs::named::<&str>(&[]), Tabs::NONE);
}

#[test]
fn categories_are_kept_by_their_names() {
    for category in Category::ALL {
        assert_eq!(Category::named(category.name()), Some(category));
    }
    assert_eq!(Category::named("Promotions"), None);
}
