use ore_core::{Action, MailIntent, Timestamp, fixture};
use ore_ui::{Contrast, PaneStyle, Theme};
use rune::{Cx, ElementInfo, Env, Runtime};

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

fn view(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(true, Contrast::Standard, PaneStyle::Separate);
    rune_kit::root(el().w_full().h_full().child(super::view(host, scheme)), Vec::new())
}

/// The page on `store`'s `scope`, in a pane `width` points wide.
fn pane(store: MailStore, scope: Scope, width: f32) -> Runtime<Host> {
    let host = Host { theme: Theme::ore(), store, scope, overview: Overview::default(), opened: Vec::new() };
    let mut rt = Runtime::new(host, view, (width, 1600.0), Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

/// The page on the demo's inboxes, in a pane with room for its two lists side by side.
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
    let all = store.messages_in(Scope::AllInboxes);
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
    assert_eq!(said(&rt, "overview-people-count"), glance.writers.len().to_string());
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
    assert_eq!(label(&rt, "overview-flagged"), format!("{} Flagged", glance.flagged.len()));
    assert_eq!(label(&rt, "overview-files"), format!("{} With files", glance.with_files.len()));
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
fn everyone_who_waits_has_a_card_of_their_own_as_large_as_the_next() {
    let rt = demo();
    let glance = glance(&rt.state);
    let cards: Vec<ElementInfo> =
        glance.writers.iter().map(|writer| element(&rt, &format!("overview-person-{}", writer.newest.0))).collect();

    assert!(cards.len() > 1, "the demo has more than one person waiting");
    let [_, top, wide, tall] = cards[0].rect;
    for pair in cards.windows(2) {
        let [before, after] = [pair[0].rect, pair[1].rect];
        assert_eq!([after[1], after[2], after[3]], [top, wide, tall], "alike, on one line");
        assert!(after[0] >= before[0] + before[2], "one after another, newest first");
    }
}

#[test]
fn a_press_on_what_was_flagged_opens_it() {
    let mut rt = demo();
    let glance = glance(&rt.state);
    let kept = *glance.flagged.first().expect("the demo has flagged mail");
    let key = format!("overview-kept-{}", kept.0);

    assert_eq!(said(&rt, "overview-kept-count"), glance.flagged.len().to_string());
    assert!(label(&rt, &key).ends_with(", flagged"));
    press(&mut rt, &key);
    assert_eq!(rt.state.opened, [kept]);
}

#[test]
fn a_press_on_a_file_opens_the_message_it_came_with() {
    let mut rt = demo();
    let glance = glance(&rt.state);
    let carrying = *glance.with_files.first().expect("the demo has mail with files");
    let key = format!("overview-file-{}", carrying.0);

    assert_eq!(said(&rt, "overview-recent-files-count"), glance.with_files.len().to_string());
    let message = rt.state.store.message(carrying).expect("the message");
    let file = message.files().next().expect("its first file").file_name(ore_core::Platform::current());
    assert_eq!(label(&rt, &key), format!("{file}, from {}", message.from.display_name()));
    press(&mut rt, &key);
    assert_eq!(rt.state.opened, [carrying]);
}

#[test]
fn it_sums_up_the_scope_the_list_shows_and_no_other() {
    let scope = Scope::Mailbox(fixture::PERSONAL_INBOX);
    let rt = pane(fixture::demo(), scope, 960.0);
    let store = &rt.state.store;

    assert_eq!(said(&rt, "overview-where"), store.title(scope).to_uppercase());
    assert_eq!(label(&rt, "overview-total"), format!("{} Messages", store.messages_in(scope).len()));
    let listed = store.messages_in(scope);
    let glance = glance(&rt.state);
    let writers = glance.writers.iter().map(|writer| &writer.newest);
    let mut shown = writers.chain(&glance.flagged).chain(&glance.with_files);
    assert!(shown.all(|id| listed.contains(id)), "all of it is in the list beside it");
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
fn the_faces_it_shows_are_those_of_who_waits_and_of_what_was_flagged() {
    let rt = demo();
    let host = &rt.state;
    let glance = glance(host);
    let from = |id: &MessageId| host.store.message(*id).map(|message| message.from.email.as_str());
    let expected: Vec<&str> =
        glance.writers.iter().map(|writer| &writer.newest).chain(&glance.flagged).filter_map(from).collect();

    assert!(!expected.is_empty());
    assert_eq!(faces(host), expected);
}

#[test]
fn the_two_lists_stand_side_by_side_where_there_is_room_and_one_over_the_other_where_not() {
    let roomy = demo();
    let [kept, files] = ["overview-kept", "overview-recent-files"].map(|key| element(&roomy, key).rect);
    assert_eq!(kept[1], files[1], "side by side");
    assert!((kept[2] - files[2]).abs() < 0.5, "each as wide as the other");
    assert!(files[0] >= kept[0] + kept[2] + space::LG - 0.5, "a gap between them");

    let narrow = pane(fixture::demo(), Scope::AllInboxes, 440.0);
    let hero = element(&narrow, "overview-hero").rect;
    let [kept, files] = ["overview-kept", "overview-recent-files"].map(|key| element(&narrow, key).rect);
    assert!(files[1] >= kept[1] + kept[3], "one over the other");
    assert_eq!([kept[0], kept[2]], [hero[0], hero[2]], "each as wide as the hero");
    assert_eq!([files[0], files[2]], [hero[0], hero[2]]);
}

#[test]
fn the_page_keeps_to_its_measure_in_the_middle_of_a_wide_pane_and_within_a_narrow_one() {
    let wide = pane(fixture::demo(), Scope::AllInboxes, 1400.0);
    let [x, _, across, _] = element(&wide, "overview-hero").rect;
    assert!((across - (MEASURE - 2.0 * space::LG)).abs() < 0.5, "no wider than it reads well: {across}");
    assert!((x + across / 2.0 - 700.0).abs() < 0.5, "in the middle of the pane");

    for width in [360.0, 440.0, 960.0] {
        let rt = pane(fixture::demo(), Scope::AllInboxes, width);
        for key in ["overview-greeting", "overview-hero", "overview-people", "overview-kept", "overview-recent-files"] {
            let [x, _, across, _] = element(&rt, key).rect;
            assert!(x >= space::LG - 0.5 && x + across <= width - space::LG + 0.5, "{key} at {width}: {x}+{across}");
        }
        let hero = element(&rt, "overview-hero").rect;
        let inside = ["overview-where", "overview-week", "overview-counts"].map(|key| element(&rt, key).rect);
        for [x, y, across, tall] in inside {
            assert!(x >= hero[0] && x + across <= hero[0] + hero[2] + 0.5, "inside the hero at {width}");
            assert!(y >= hero[1] && y + tall <= hero[1] + hero[3] + 0.5, "inside the hero at {width}");
        }
    }
}
