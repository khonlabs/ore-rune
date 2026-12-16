use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use ore_feature_settings::Removal;
use ore_net::{Fetch, FetchError};
use ore_ui::Contrast;

use super::*;
use crate::app::disk::{Done, Source};
use crate::app::fake_web::FakeWeb;

/// A square picture `side` pixels across.
fn square(side: u32) -> Vec<u8> {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}"><rect width="{side}" height="{side}"/></svg>"#)
        .into_bytes()
}

/// A source that gives one answer for every domain, and notes each domain asked.
struct Always {
    answer: Answer,
    asked: Mutex<Vec<String>>,
}

impl Always {
    fn new(answer: Answer) -> Arc<Self> {
        Arc::new(Self { answer, asked: Mutex::default() })
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl LogoSource for Always {
    fn logo(&self, domain: &str) -> Answer {
        self.asked.lock().unwrap().push(domain.to_owned());
        self.answer.clone()
    }
}

/// Faces whose logos come from `source`, beside a disk in memory, both woken through the wake
/// it gives, which wakes the channel it gives.
fn faces(source: Arc<dyn LogoSource>) -> (Avatars, Disk, Wake, Receiver<()>) {
    let (wake, woken) = mpsc::channel();
    let waker = Wake::default();
    waker.set(Arc::new(move || wake.send(()).unwrap_or(())));
    let disk = Disk::start(Source::Memory, waker.clone());
    (Avatars::new(source, waker.clone()), disk, waker, woken)
}

/// Shows the faces of `domains` until every logo wanted has come, as the window's polls would.
fn show(avatars: &mut Avatars, disk: &mut Disk, woken: &Receiver<()>, domains: &[&str]) {
    let domains: Vec<String> = domains.iter().map(|&domain| domain.to_owned()).collect();
    let now = ore_ui::format::now();
    loop {
        let finished: Vec<Done> = disk.finished().collect();
        for done in finished {
            if let Done::Logo(domain, kept) = done {
                avatars.recalled(domain, kept, disk, now);
            }
        }
        avatars.show(&domains, disk, now);
        if avatars.is_settled() {
            return;
        }
        woken.recv_timeout(Duration::from_secs(10)).expect("finished work wakes the window");
    }
}

/// What the disk kept of `domain`'s logo.
fn kept(disk: &mut Disk, woken: &Receiver<()>, domain: &str) -> Option<Kept> {
    disk.recall_logo(domain.to_owned());
    loop {
        for done in disk.finished() {
            if let Done::Logo(recalled, kept) = done
                && recalled == domain
            {
                return kept;
            }
        }
        woken.recv_timeout(Duration::from_secs(10)).expect("the disk answers");
    }
}

#[test]
fn a_logo_is_fetched_once_decoded_and_kept_for_the_next_run() {
    let source = Always::new(Answer::Logo(square(64).into()));
    let (mut avatars, mut disk, _, woken) = faces(source.clone());
    assert!(avatars.logo("studio.example").is_none());

    show(&mut avatars, &mut disk, &woken, &["studio.example"]);
    let logo = avatars.logo("studio.example").expect("the logo shows");
    assert_eq!(logo.size(), Some([128, 128]), "drawn at twice its size");
    assert_eq!(source.asked(), ["studio.example"]);
    let kept = kept(&mut disk, &woken, "studio.example").expect("kept for the next run");
    assert_eq!(kept.logo.as_deref(), Some(&square(64)[..]));

    show(&mut avatars, &mut disk, &woken, &["studio.example"]);
    assert_eq!(source.asked(), ["studio.example"], "asked once a run");
}

#[test]
fn a_run_shows_the_logo_an_earlier_one_kept_without_asking_the_web() {
    let (mut avatars, mut disk, wake, woken) = faces(Always::new(Answer::Logo(square(64).into())));
    show(&mut avatars, &mut disk, &woken, &["studio.example"]);

    // The next run, on the same disk: the logo comes from it.
    let source = Always::new(Answer::Unreached);
    let mut next = Avatars::new(source.clone(), wake);
    show(&mut next, &mut disk, &woken, &["studio.example"]);
    assert!(next.logo("studio.example").is_some());
    assert!(source.asked().is_empty());
}

#[test]
fn a_favicon_too_small_to_read_is_no_logo_and_kept_as_none() {
    // Drawn at twice its size, an 8-pixel picture is 16 across: a smudge at a face's size.
    let (mut avatars, mut disk, _, woken) = faces(Always::new(Answer::Logo(square(8).into())));
    show(&mut avatars, &mut disk, &woken, &["tiny.example"]);
    assert!(avatars.logo("tiny.example").is_none());
    let kept = kept(&mut disk, &woken, "tiny.example").expect("what the web said is kept");
    assert_eq!(kept.logo, None);

    let (mut avatars, mut disk, _, woken) = faces(Always::new(Answer::Logo(Arc::from(&b"not a picture"[..]))));
    show(&mut avatars, &mut disk, &woken, &["broken.example"]);
    assert!(avatars.logo("broken.example").is_none());
}

#[test]
fn a_domain_out_of_reach_shows_initials_and_keeps_nothing() {
    let source = Always::new(Answer::Unreached);
    let (mut avatars, mut disk, _, woken) = faces(source.clone());
    show(&mut avatars, &mut disk, &woken, &["far.example"]);
    assert!(avatars.logo("far.example").is_none());
    assert_eq!(kept(&mut disk, &woken, "far.example"), None, "asked again next run");

    show(&mut avatars, &mut disk, &woken, &["far.example"]);
    assert_eq!(source.asked(), ["far.example"], "not again until a while has passed");
}

#[test]
fn forgetting_lets_every_logo_go_here_and_on_the_disk() {
    let (mut avatars, mut disk, _, woken) = faces(Always::new(Answer::Logo(square(64).into())));
    show(&mut avatars, &mut disk, &woken, &["studio.example"]);
    assert!(avatars.forget(&mut disk, ore_ui::format::now()), "a logo drawn went");
    assert!(avatars.logo("studio.example").is_none());
    assert_eq!(kept(&mut disk, &woken, "studio.example"), None);
}

/// A web that answers every address with `answer`.
struct Answering(Result<Vec<u8>, FetchError>);

impl Fetch for Answering {
    fn picture(&self, _: &str) -> Result<Vec<u8>, FetchError> {
        self.0.clone()
    }
}

#[test]
fn the_web_is_asked_for_a_domains_favicon_and_what_it_answers_is_read_as_such() {
    let url = "https://www.google.com/s2/favicons?domain=studio.example&sz=128";
    let web = Arc::new(FakeWeb::with(url, b"<png>"));
    let logos = WebLogos::new(web.clone());
    assert_eq!(logos.logo("studio.example"), Answer::Logo(Arc::from(&b"<png>"[..])));
    assert_eq!(logos.logo("lamp.example"), Answer::Lacking, "404: it has none");
    assert_eq!(web.asked(), [url.replace("studio", "lamp"), url.to_owned()]);

    let answer = |answer| WebLogos::new(Arc::new(Answering(answer))).logo("studio.example");
    assert_eq!(answer(Err(FetchError::Unreachable("offline".into()))), Answer::Unreached);
    assert_eq!(answer(Err(FetchError::Status(503))), Answer::Unreached, "failing for now");
    assert_eq!(answer(Err(FetchError::Status(429))), Answer::Unreached, "busy for now");
    assert_eq!(answer(Err(FetchError::TooLarge)), Answer::Lacking);
}

#[test]
fn the_demo_draws_its_companies_marks_and_none_for_anyone_else() {
    let Answer::Logo(mark) = DemoLogos.logo("skyair.example") else { panic!("the demo airline has a mark") };
    assert!(mark.starts_with(b"<svg"));
    assert_eq!(DemoLogos.logo("example.com"), Answer::Lacking);
}

// In the window.

/// What the face of `message`'s row is drawn on, once its fill has turned.
fn face_fill(rt: &mut rune::Runtime<crate::app::App>, message: ore_core::MessageId) -> rune::Color {
    rt.frame(1.0);
    let key = format!("message-{}-face", message.0);
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(&key)).expect("the row is on screen").fill
}

#[test]
fn the_list_shows_a_companys_logo_and_initials_for_the_persons_own_until_logos_are_turned_off() {
    use ore_core::Scope;
    use ore_feature_settings::Choice;

    use crate::testing::{demo, settle, window};

    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);
    let store = &rt.state.store;
    let from = |email: &str| {
        let inboxes = store.messages_in(Scope::AllInboxes);
        inboxes.iter().copied().find(|&id| store.message(id).is_some_and(|m| m.from.is(email))).unwrap()
    };
    let (company, colleague) = (from("news@rust-weekly.example"), from("ploy@ore.example"));
    let ground = rt.state.theme.scheme(false, Contrast::Standard).logo_ground;
    assert_eq!(face_fill(&mut rt, company), ground, "the company's logo");
    assert_ne!(face_fill(&mut rt, colleague), ground, "the person's own organisation: initials");

    rt.update(|app, _| app.make_choice(Choice::SenderLogos(false)));
    settle(&mut rt, &woken);
    assert_ne!(face_fill(&mut rt, company), ground, "turned off, initials");
    assert!(rt.state.avatars.logo("rust-weekly.example").is_none(), "and the logos forgotten");

    rt.update(|app, _| app.make_choice(Choice::SenderLogos(true)));
    settle(&mut rt, &woken);
    assert_eq!(face_fill(&mut rt, company), ground, "on again, fetched afresh");
}

#[test]
fn removing_an_account_forgets_the_logos_of_those_who_wrote_to_it() {
    use ore_core::Scope;

    use crate::testing::{demo, settle, window};

    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);
    let store = &rt.state.store;
    let inboxes = store.messages_in(Scope::AllInboxes);
    let company =
        inboxes.iter().copied().find(|&id| store.message(id).is_some_and(|m| m.from.is("news@rust-weekly.example")));
    let account = store.message(company.unwrap()).unwrap().account;
    let all_mail = store.messages_in(Scope::AllMail);
    let mut elsewhere = all_mail.iter().filter_map(|&id| store.message(id)).filter(|m| m.account != account);
    let heard = elsewhere.any(|m| m.from.email.ends_with("@rust-weekly.example"));
    assert!(!heard, "only the account removed heard from the company");
    assert!(rt.state.avatars.logo("rust-weekly.example").is_some());

    rt.update(|app, tx| app.remove_account(account, Removal::Here, tx.clock()));
    settle(&mut rt, &woken);
    assert!(rt.state.avatars.logo("rust-weekly.example").is_none(), "its logo went with it");
}

#[test]
fn recents_has_the_logos_of_those_who_wrote_though_no_list_shows_them() {
    let (mut rt, woken) = crate::testing::window(crate::testing::scene("home-recents"));
    crate::testing::settle(&mut rt, &woken);
    assert!(!rt.state.shows_pane(Shows::List), "home alone");
    let faces = sidebar::faces(&rt.state);
    let from_companies: Vec<&&str> = faces.iter().filter(|email| email.contains("rust-weekly")).collect();
    assert!(!from_companies.is_empty());
    assert!(from_companies.iter().all(|email| rt.state.logo(email).is_some()));
}
