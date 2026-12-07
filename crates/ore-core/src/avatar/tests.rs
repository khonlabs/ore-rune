use std::sync::Arc;

use jiff::{SignedDuration, Timestamp};

use super::*;
use crate::{SenderAlias, fixture};

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_797_000_000 + second).unwrap()
}

fn logo(bytes: &[u8]) -> Arc<[u8]> {
    Arc::from(bytes)
}

fn wanted(logos: &mut Logos, domain: &str, now: Timestamp) -> Vec<Effect> {
    step(logos, Event::Wanted(domain.to_owned()), now)
}

fn recalled(logos: &mut Logos, domain: &str, kept: Option<Kept>, now: Timestamp) -> Vec<Effect> {
    step(logos, Event::Recalled { domain: domain.to_owned(), kept }, now)
}

fn fetched(logos: &mut Logos, domain: &str, answer: Answer, now: Timestamp) -> Vec<Effect> {
    step(logos, Event::Fetched { domain: domain.to_owned(), answer }, now)
}

fn keep(domain: &str, logo: Option<Arc<[u8]>>, checked: Timestamp) -> Effect {
    Effect::Keep { domain: domain.to_owned(), kept: Kept { logo, checked } }
}

fn ago(now: Timestamp, age: SignedDuration) -> Timestamp {
    now.checked_sub(age).unwrap()
}

#[test]
fn a_logo_is_looked_up_by_the_domain_an_organisation_writes_from() {
    assert_eq!(logo_domain("notifications@mail.github.com").as_deref(), Some("github.com"));
    assert_eq!(logo_domain("Someone@KU.AC.TH").as_deref(), Some("ku.ac.th"), "under a country's own second level");
    assert_eq!(logo_domain("news@bbc.co.uk").as_deref(), Some("bbc.co.uk"));
    assert_eq!(logo_domain("billing@shop.example").as_deref(), Some("shop.example"));
    assert_eq!(logo_domain("a@xn--o3cw4h.xn--o3cw4h").as_deref(), Some("xn--o3cw4h.xn--o3cw4h"), "a Thai domain");
}

#[test]
fn mailbox_providers_and_what_isnt_a_plain_domain_have_no_logo() {
    for email in [
        "me@gmail.com",
        "me@icloud.com",
        "me@hotmail.co.th",
        "x@privaterelay.appleid.com",
        "me@co.uk",
        "me@localhost",
        "me@192.168.0.1",
        "me@exa_mple.com",
        "me@例え.jp",
        "no-at-sign",
        "me@.com",
    ] {
        assert_eq!(logo_domain(email), None, "{email}");
    }
}

#[test]
fn mail_from_the_persons_own_organisation_shows_no_logo() {
    let mut store = fixture::demo();
    assert_eq!(store.logo_domain("ploy@ore.example"), None, "the work account writes from ore.example");
    assert_eq!(store.logo_domain("news@rust-weekly.example").as_deref(), Some("rust-weekly.example"));

    let mut work = store.account(fixture::WORK).unwrap().clone();
    work.aliases.push(SenderAlias::new("nok@rust-weekly.example"));
    store.edit_account(work.id, crate::AccountEdit::Aliases(work.aliases)).unwrap();
    assert_eq!(store.logo_domain("news@rust-weekly.example"), None, "nor from an address of their own");
}

#[test]
fn a_domain_is_recalled_then_fetched_once_and_kept() {
    let mut logos = Logos::default();
    let now = at(0);
    assert_eq!(wanted(&mut logos, "shop.example", now), [Effect::Recall("shop.example".to_owned())]);
    assert_eq!(wanted(&mut logos, "shop.example", now), [], "asked once");
    assert!(!logos.is_settled());

    assert_eq!(recalled(&mut logos, "shop.example", None, now), [Effect::Fetch("shop.example".to_owned())]);
    assert_eq!(logos.logo("shop.example"), None);
    let png = logo(b"png");
    assert_eq!(
        fetched(&mut logos, "shop.example", Answer::Logo(png.clone()), now),
        [keep("shop.example", Some(png.clone()), now)]
    );
    assert_eq!(logos.logo("shop.example"), Some(&png));
    assert!(logos.is_settled());
    assert_eq!(wanted(&mut logos, "shop.example", at(60)), []);
}

#[test]
fn what_an_earlier_run_learned_holds_until_it_is_old() {
    let now = at(0);
    let png = logo(b"png");

    let mut logos = Logos::default();
    wanted(&mut logos, "fresh.example", now);
    let fresh = Kept { logo: Some(png.clone()), checked: ago(now, LOGO_MAX_AGE - SignedDuration::from_hours(1)) };
    assert_eq!(recalled(&mut logos, "fresh.example", Some(fresh), now), []);
    assert_eq!(logos.get("fresh.example"), Some(&Logo::Known(png.clone())));

    wanted(&mut logos, "none.example", now);
    let lacking = Kept { logo: None, checked: ago(now, LACKING_MAX_AGE - SignedDuration::from_hours(1)) };
    assert_eq!(recalled(&mut logos, "none.example", Some(lacking), now), []);
    assert_eq!(logos.get("none.example"), Some(&Logo::Lacking));

    wanted(&mut logos, "lacked.example", now);
    let lacked_long_ago = Kept { logo: None, checked: ago(now, LACKING_MAX_AGE) };
    assert_eq!(
        recalled(&mut logos, "lacked.example", Some(lacked_long_ago), now),
        [Effect::Fetch("lacked.example".to_owned())],
        "asked again after a week"
    );
}

#[test]
fn an_old_logo_shows_while_it_is_asked_for_again_and_stays_if_no_new_one_comes() {
    let now = at(0);
    let old = logo(b"old");
    let mut logos = Logos::default();
    for domain in ["a.example", "b.example", "c.example"] {
        wanted(&mut logos, domain, now);
        let kept = Kept { logo: Some(old.clone()), checked: ago(now, LOGO_MAX_AGE) };
        assert_eq!(recalled(&mut logos, domain, Some(kept), now), [Effect::Fetch(domain.to_owned())]);
        assert_eq!(logos.logo(domain), Some(&old), "shown meanwhile");
    }

    let new = logo(b"new");
    assert_eq!(fetched(&mut logos, "a.example", Answer::Logo(new.clone()), now), [keep("a.example", Some(new), now)]);
    assert_eq!(
        fetched(&mut logos, "b.example", Answer::Lacking, now),
        [keep("b.example", Some(old.clone()), now)],
        "one bad answer keeps the old logo another month"
    );
    assert_eq!(fetched(&mut logos, "c.example", Answer::Unreached, now), [], "nothing learned, nothing kept");
    assert_eq!(logos.logo("b.example"), Some(&old));
    assert_eq!(logos.logo("c.example"), Some(&old));
    let mut shown: Vec<(&str, &[u8])> = logos.logos().map(|(domain, logo)| (domain, &logo[..])).collect();
    shown.sort_unstable();
    assert_eq!(shown, [("a.example", &b"new"[..]), ("b.example", b"old"), ("c.example", b"old")]);
}

#[test]
fn a_domain_without_a_logo_is_kept_as_such_and_one_out_of_reach_is_asked_again_later() {
    let now = at(0);
    let mut logos = Logos::default();
    wanted(&mut logos, "none.example", now);
    recalled(&mut logos, "none.example", None, now);
    assert_eq!(fetched(&mut logos, "none.example", Answer::Lacking, now), [keep("none.example", None, now)]);
    assert_eq!(logos.get("none.example"), Some(&Logo::Lacking));

    wanted(&mut logos, "far.example", now);
    recalled(&mut logos, "far.example", None, now);
    assert_eq!(fetched(&mut logos, "far.example", Answer::Unreached, now), []);
    assert_eq!(logos.get("far.example"), Some(&Logo::Unreached { at: now }));
    let soon = now.checked_add(UNREACHED_RETRY - SignedDuration::from_secs(1)).unwrap();
    assert_eq!(wanted(&mut logos, "far.example", soon), []);
    let later = now.checked_add(UNREACHED_RETRY).unwrap();
    assert_eq!(wanted(&mut logos, "far.example", later), [Effect::Fetch("far.example".to_owned())]);
    assert_eq!(wanted(&mut logos, "none.example", later), [], "a domain with none isn't asked about again");
}

#[test]
fn forgetting_throws_every_logo_away_and_answers_from_before_change_nothing() {
    let now = at(0);
    let mut logos = Logos::default();
    wanted(&mut logos, "shop.example", now);
    wanted(&mut logos, "kept.example", now);
    recalled(&mut logos, "kept.example", None, now);
    assert_eq!(step(&mut logos, Event::Forget, now), [Effect::Clear]);
    assert!(logos.get("shop.example").is_none());

    assert_eq!(recalled(&mut logos, "shop.example", None, now), [], "asked before it was forgotten");
    assert_eq!(fetched(&mut logos, "kept.example", Answer::Logo(logo(b"png")), now), [], "and not kept again");
    assert_eq!(logos.logo("kept.example"), None);
    assert!(logos.is_settled());
}
