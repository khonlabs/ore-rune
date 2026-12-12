use ore_core::{Action, MailIntent, Timestamp, fixture};
use ore_ui::{Contrast, Theme};
use rune::{Cx, ElementInfo, Env, Runtime, el};

use super::*;

struct Host {
    theme: Theme,
    store: MailStore,
    scope: Scope,
    overview: Overview,
    /// The messages the page asked to open, in turn.
    opened: Vec<MessageId>,
}

impl OverviewHost for Host {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn scope(&self) -> Scope {
        self.scope
    }

    fn overview(&self) -> &Overview {
        &self.overview
    }

    fn open(&mut self, message: MessageId) {
        self.opened.push(message);
    }

    fn logo(&self, _: &str) -> Option<&Image> {
        None
    }
}

/// The overview at the head of a page, as the board it leads holds it.
fn view(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(true, Contrast::Standard);
    rune_kit::root(el().w_full().h_full().child(super::view(host, scheme)), Vec::new())
}

/// The overview of `store`'s `scope`, on a page `width` points wide.
fn pane(store: MailStore, scope: Scope, width: f32) -> Runtime<Host> {
    let host = Host { theme: Theme::ore(), store, scope, overview: Overview::default(), opened: Vec::new() };
    let mut rt = Runtime::new(host, view, (width, 1600.0), Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

/// The overview of the demo's inboxes, on a page with room for the people beside the greeting.
fn demo() -> Runtime<Host> {
    pane(fixture::demo(), Scope::AllInboxes, 960.0)
}

fn settle(rt: &mut Runtime<Host>) {
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);
}

fn find(rt: &Runtime<Host>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|element| !element.exiting && element.key.as_deref() == Some(key))
}

fn element(rt: &Runtime<Host>, key: &str) -> ElementInfo {
    find(rt, key).unwrap_or_else(|| panic!("{key} shows"))
}

fn said(rt: &Runtime<Host>, key: &str) -> String {
    element(rt, key).text.unwrap_or_else(|| panic!("{key} is a text"))
}

fn label(rt: &Runtime<Host>, key: &str) -> String {
    element(rt, key).label.unwrap_or_else(|| panic!("{key} is named"))
}

fn press(rt: &mut Runtime<Host>, key: &str) {
    let [x, y, wide, tall] = element(rt, key).rect;
    let (x, y) = (x + wide / 2.0, y + tall / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// The demo with every message in its inboxes read.
fn all_read() -> MailStore {
    let mut store = fixture::demo();
    let all = store.messages_in(Scope::AllInboxes).into_owned();
    store.apply(&MailIntent::new(Action::MarkRead(true), all), Timestamp::UNIX_EPOCH).unwrap();
    store
}

#[test]
fn it_greets_the_person_by_the_first_of_their_names_and_says_where_it_looks() {
    let rt = demo();
    let store = &rt.state.store;
    let name = store.accounts().first().and_then(|account| account.display_name.split_whitespace().next());
    let name = name.expect("the demo's first account sends under a name");

    let greeting = said(&rt, "overview-greeting");
    assert!(greeting.ends_with(&format!(", {name}")), "{greeting:?} greets {name}");
    assert_eq!(element(&rt, "overview-greeting").role, "heading");
    assert_eq!(said(&rt, "overview-where"), store.title(Scope::AllInboxes).to_uppercase());
    let day = said(&rt, "overview-day");
    assert_eq!(day, day.to_uppercase(), "the day stands over it in capitals");
}

#[test]
fn the_figure_is_the_unread_mail_the_sidebar_counts_from_the_people_who_wrote_it() {
    let rt = demo();
    let host = &rt.state;
    let glance = glance(host);
    assert!(glance.unread > 0, "the demo has unread mail");

    assert_eq!(said(&rt, "overview-unread"), host.store.unread_count(Scope::AllInboxes).to_string());
    let people = match glance.writers.len() {
        1 => "from 1 person".to_owned(),
        people => format!("from {people} people"),
    };
    assert_eq!(said(&rt, "overview-from"), people);
    assert!(find(&rt, "overview-caught-up").is_none());
}

#[test]
fn with_nothing_unread_it_says_so_in_place_of_the_figure_and_no_one_waits() {
    let rt = pane(all_read(), Scope::AllInboxes, 960.0);

    assert_eq!(said(&rt, "overview-caught-up"), "All caught up");
    assert!(find(&rt, "overview-unread").is_none());
    assert!(find(&rt, "overview-people").is_none(), "no strip of people with no one in it");
    assert!(find(&rt, "overview-hero").is_some(), "the rest of the hero stays");
}

#[test]
fn the_counts_under_the_figure_are_the_scopes_own_and_name_themselves() {
    let rt = demo();
    let glance = glance(&rt.state);

    assert_eq!(label(&rt, "overview-today"), format!("{} Today", glance.today()));
    assert_eq!(label(&rt, "overview-flagged"), format!("{} Flagged", glance.flagged));
    assert_eq!(label(&rt, "overview-files"), format!("{} With files", glance.with_files));
    assert_eq!(label(&rt, "overview-total"), format!("{} Messages", glance.total));

    // Four across the hero, each as wide as the next.
    let counts =
        ["overview-today", "overview-flagged", "overview-files", "overview-total"].map(|key| element(&rt, key));
    let [first, .., last] = &counts;
    assert!(counts.iter().all(|count| (count.rect[2] - first.rect[2]).abs() < 0.5 && count.rect[1] == first.rect[1]));
    assert!(first.rect[0] < last.rect[0]);
}

#[test]
fn the_week_is_one_picture_read_out_a_day_at_a_time() {
    let rt = demo();
    let glance = glance(&rt.state);
    let week = element(&rt, "overview-week");

    assert_eq!(week.role, "img");
    let spoken = week.label.expect("read out");
    let days: Vec<&str> = spoken.strip_prefix("Mail this week: ").expect("says what it is").split(", ").collect();
    assert_eq!(days.len(), DAYS);
    assert_eq!(days[DAYS - 1], format!("today {}", glance.today()));
    for (said, count) in days.iter().zip(glance.by_day) {
        assert!(said.ends_with(&format!(" {count}")), "{said:?} counts {count}");
    }
}

#[test]
fn a_press_on_a_person_opens_the_newest_of_theirs() {
    let mut rt = demo();
    let glance = glance(&rt.state);
    let newest = glance.writers.first().expect("someone wrote").newest;
    let key = format!("overview-person-{}", newest.0);

    let card = element(&rt, &key);
    assert_eq!(card.role, "button");
    let message = rt.state.store.message(newest).expect("their newest");
    let named = card.label.expect("named");
    assert!(named.starts_with(message.from.display_name()), "{named:?} says who");
    assert!(named.contains(message.display_subject()), "{named:?} says what about");

    press(&mut rt, &key);
    assert_eq!(rt.state.opened, [newest]);
}

#[test]
fn everyone_who_waits_has_a_face_of_their_own_under_the_strips_name_newest_first() {
    let rt = demo();
    let glance = glance(&rt.state);
    let people: Vec<ElementInfo> =
        glance.writers.iter().map(|writer| element(&rt, &format!("overview-person-{}", writer.newest.0))).collect();

    assert!(people.len() > 1, "the demo has more than one person waiting");
    let [_, top, wide, tall] = people[0].rect;
    for pair in people.windows(2) {
        let [before, after] = [pair[0].rect, pair[1].rect];
        assert_eq!([after[1], after[2], after[3]], [top, wide, tall], "alike, on one line");
        assert!(after[0] >= before[0] + before[2], "one after another, newest first");
    }
    let strip = element(&rt, "overview-people-strip").rect;
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("WAITING ON YOU") && e.rect[1] < strip[1]));
}

#[test]
fn someone_with_several_unread_messages_says_how_many_and_which_is_newest() {
    let mut store = fixture::demo();
    let all = store.messages_in(Scope::AllInboxes).into_owned();
    store.apply(&MailIntent::new(Action::MarkRead(false), all), Timestamp::UNIX_EPOCH).unwrap();
    let rt = pane(store, Scope::AllInboxes, 960.0);
    let glance = glance(&rt.state);
    let twice = glance.writers.iter().find(|writer| writer.unread > 1).expect("the demo has someone who wrote twice");

    let named = label(&rt, &format!("overview-person-{}", twice.newest.0));
    assert!(named.contains(&format!("{} unread messages, newest", twice.unread)), "{named:?}");
}

#[test]
fn it_sums_up_the_scope_the_board_shows_and_no_other() {
    let scope = Scope::Mailbox(fixture::PERSONAL_INBOX);
    let rt = pane(fixture::demo(), scope, 960.0);
    let store = &rt.state.store;

    assert_eq!(said(&rt, "overview-where"), store.title(scope).to_uppercase());
    assert_eq!(label(&rt, "overview-total"), format!("{} Messages", store.messages_in(scope).len()));
    let listed = store.messages_in(scope);
    let glance = glance(&rt.state);
    assert!(glance.writers.iter().all(|writer| listed.contains(&writer.newest)), "who waits, waits on the board");
}

#[test]
fn the_scope_is_counted_once_until_its_mail_changes() {
    let mut rt = demo();
    let before = glance(&rt.state);
    assert!(Rc::ptr_eq(&before, &glance(&rt.state)), "kept while nothing changes");

    let unread = before.writers.first().expect("unread mail").newest;
    rt.update(|host, _| {
        host.store.apply(&MailIntent::new(Action::MarkRead(true), [unread]), Timestamp::UNIX_EPOCH).unwrap();
    });
    let after = glance(&rt.state);
    assert_eq!(after.unread + 1, before.unread, "counted again once the store changed");

    settle(&mut rt);
    assert_eq!(said(&rt, "overview-unread"), after.unread.to_string(), "and the page says so");
}

#[test]
fn the_faces_it_shows_are_those_of_who_waits() {
    let rt = demo();
    let host = &rt.state;
    let glance = glance(host);
    let from = |writer: &ore_core::glance::Writer| host.store.message(writer.newest).map(|m| m.from.email.as_str());
    let expected: Vec<&str> = glance.writers.iter().filter_map(from).collect();

    assert!(!expected.is_empty());
    assert_eq!(faces(host), expected);
}

#[test]
fn the_people_stand_across_from_the_greeting_where_there_is_room_and_under_it_where_not() {
    let roomy = demo();
    let [greeting, people] = ["overview-greeting", "overview-people"].map(|key| element(&roomy, key).rect);
    assert!(people[0] >= greeting[0] + GREETING_LEAST, "across from it");
    assert!(people[1] < greeting[1] + greeting[3] && greeting[1] < people[1] + people[3], "on one line");
    assert!((people[0] + people[2] - 960.0).abs() < 0.5, "at the page's far edge");

    let narrow = pane(fixture::demo(), Scope::AllInboxes, 440.0);
    let [greeting, people] = ["overview-greeting", "overview-people"].map(|key| element(&narrow, key).rect);
    assert!(people[1] >= greeting[1] + greeting[3], "under it");
}

#[test]
fn the_counts_stand_beside_the_figure_on_a_wide_page_and_under_it_on_a_narrow_one() {
    let roomy = demo();
    let [week, counts] = ["overview-week", "overview-counts"].map(|key| element(&roomy, key).rect);
    assert!(counts[0] >= week[0] + week[2], "beside the week");
    assert!(counts[1] < week[1] + week[3], "on its line");

    let narrow = pane(fixture::demo(), Scope::AllInboxes, 440.0);
    let [week, counts] = ["overview-week", "overview-counts"].map(|key| element(&narrow, key).rect);
    assert!(counts[1] >= week[1] + week[3], "under it");
}

#[test]
fn everything_keeps_within_the_page_and_the_hero_holds_what_is_its_own() {
    for width in [360.0, 440.0, 960.0, 1400.0] {
        let rt = pane(fixture::demo(), Scope::AllInboxes, width);
        for key in ["overview-greeting", "overview-hero", "overview-people"] {
            let [x, _, across, _] = element(&rt, key).rect;
            assert!(x >= -0.5 && x + across <= width + 0.5, "{key} at {width}: {x}+{across}");
        }
        let hero = element(&rt, "overview-hero").rect;
        assert!((hero[2] - width).abs() < 0.5, "the hero runs the page's width at {width}");
        let inside = ["overview-where", "overview-week", "overview-counts"].map(|key| element(&rt, key).rect);
        for [x, y, across, tall] in inside {
            assert!(x >= hero[0] && x + across <= hero[0] + hero[2] + 0.5, "inside the hero at {width}");
            assert!(y >= hero[1] && y + tall <= hero[1] + hero[3] + 0.5, "inside the hero at {width}");
        }
    }
}
