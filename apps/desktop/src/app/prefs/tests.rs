use std::fs;
use std::sync::Arc;

use ore_core::chat::{ChatOrder, ConversationView};
use ore_core::{Category, fixture};
use ore_feature_settings::UNDO_SEND_CHOICES;
use ore_feature_workspace::{Place, Shows, Workspace};
use ore_ui::keys::{Change as KeyChange, Keys};

use super::*;
use crate::app::fake_web::FakeWeb;
use crate::app::{App, Outside};
use crate::testing::{said, settle, window};

fn wake() -> Wake {
    Wake::default()
}

/// The person writes from `address` as `guide` says.
fn style(address: &str, guide: &str) -> Change {
    Change::Style { address: address.to_owned(), guide: guide.to_owned() }
}

#[test]
fn with_nothing_kept_the_sidebar_starts_as_standard() {
    let (mut preferences, kept) = Preferences::start(Prefs::memory(), wake());
    assert_eq!(kept.arrangement.order(), ["all-inboxes", "flagged", "snoozed", "all-sent", "all-mail"]);
    assert_eq!(kept.arrangement.closed().count(), 0);
    assert_eq!(kept.choices, Choices::DEFAULT);
    assert_eq!(preferences.failure(), None);
}

#[test]
fn what_the_person_changed_is_there_the_next_time_ore_starts() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let (mut preferences, _) = Preferences::start(Prefs::at(&path), wake());
    let order = vec!["all-mail", "all-inboxes", "flagged", "snoozed", "all-sent"];
    preferences.keep(Preference::Sidebar(order.clone(), vec![fixture::WORK]));
    preferences.close();
    assert_eq!(preferences.failure(), None);

    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.arrangement.order(), order);
    assert!(kept.arrangement.is_closed(fixture::WORK) && !kept.arrangement.is_closed(fixture::PERSONAL));
}

#[test]
fn the_choices_made_in_settings_are_there_the_next_time_ore_starts() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let (mut preferences, _) = Preferences::start(Prefs::at(&path), wake());
    let chosen = Choices {
        appearance: Appearance::Dark,
        panes: PaneStyle::Joined,
        window_tabs: false,
        list_density: Density::Compact,
        renderer: Renderer::Automatic,
        remote_content: RemoteContent::Load,
        sender_logos: false,
        conversation_view: ConversationView::Chat,
        group_conversations: false,
        inbox_tabs: Tabs::NONE.with(Category::Forums, true),
        chat_order: ChatOrder::OldestFirst,
        newer_mail: Reveal::Scroll,
        undo_send: UNDO_SEND_CHOICES[4],
        unread_badge: false,
        notify_new_mail: Notify::All,
        event_alerts: false,
        single_keys: false,
    };
    for choice in [
        Choice::Appearance(chosen.appearance),
        Choice::Panes(chosen.panes),
        Choice::WindowTabs(chosen.window_tabs),
        Choice::ListDensity(chosen.list_density),
        Choice::Renderer(chosen.renderer),
        Choice::RemoteContent(chosen.remote_content),
        Choice::SenderLogos(chosen.sender_logos),
        Choice::ConversationView(chosen.conversation_view),
        Choice::GroupConversations(chosen.group_conversations),
        Choice::InboxTabs(chosen.inbox_tabs),
        Choice::ChatOrder(chosen.chat_order),
        Choice::NewerMail(chosen.newer_mail),
        Choice::UndoSend(chosen.undo_send),
        Choice::UnreadBadge(chosen.unread_badge),
        Choice::NotifyNewMail(chosen.notify_new_mail),
        Choice::EventAlerts(chosen.event_alerts),
        Choice::SingleKeys(chosen.single_keys),
    ] {
        preferences.keep(Preference::Choice(choice));
    }
    preferences.close();

    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.choices, chosen);
    // Each in a shape that reads without Ore.
    let file = fs::read_to_string(&path).unwrap();
    let written = [
        r#""appearance": "dark""#,
        r#""window.panes": "joined""#,
        r#""window.use-tabs": false"#,
        r#""reading.list-density": "compact""#,
        r#""reading.sender-logos": false"#,
        r#""reading.conversation-view": "chat""#,
        r#""reading.chat-newest-first": false"#,
        r#""reading.newer-mail": "scroll""#,
        r#""sending.undo-send-seconds": 30"#,
        r#""app-icon.unread-count": false"#,
        r#""notifications.new-mail": "all""#,
        r#""notifications.event-alerts": false"#,
        r#""shortcuts.single-keys": false"#,
    ];
    for kept in written {
        assert!(file.contains(kept), "{kept} in {file}");
    }
    let tabs = &file[file.find(r#""inbox.tabs""#).expect("the tabs kept")..];
    let list = &tabs[tabs.find('[').unwrap()..=tabs.find(']').unwrap()];
    assert_eq!(list.split_whitespace().collect::<String>(), r#"["forums"]"#, "the tabs by their names");
}

#[test]
fn the_keys_the_person_changed_are_there_the_next_time_ore_starts() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let (mut preferences, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.keymap, Keymap::default());
    let mut keymap = Keymap::default();
    let archive = Keys::then('g', 'e').or(&["mod+shift+k".parse().unwrap()]);
    keymap.change(KeyChange { name: "message.archive", keys: Some(archive) });
    keymap.change(KeyChange { name: "answer.reply", keys: Some(Keys::NONE) });
    preferences.keep(Preference::Keymap(keymap.clone()));
    preferences.close();

    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.keymap, keymap);
    let written = fs::read_to_string(&path).unwrap();
    assert!(written.contains("mod+shift+k"), "keys a person can read, and write: {written}");
}

#[test]
fn which_new_mail_to_tell_of_reads_from_what_an_earlier_ore_kept_and_from_its_names() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    for (written, notify) in [
        ("true", Notify::Primary),
        ("false", Notify::Off),
        (r#""off""#, Notify::Off),
        (r#""primary""#, Notify::Primary),
        (r#""all""#, Notify::All),
        ("7", Notify::Primary),
    ] {
        fs::write(&path, format!(r#"{{ "notifications.new-mail": {written} }}"#)).unwrap();
        let (_, kept) = Preferences::start(Prefs::at(&path), wake());
        assert_eq!(kept.choices, Choices { notify_new_mail: notify, ..Choices::DEFAULT }, "{written}");
    }
}

#[test]
fn the_last_change_made_is_the_one_kept() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let (mut preferences, _) = Preferences::start(Prefs::at(&path), wake());
    preferences.keep(Preference::Sidebar(vec!["flagged"], vec![fixture::WORK]));
    preferences.keep(Preference::Sidebar(vec!["all-sent"], Vec::new()));
    preferences.close();

    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.arrangement.order(), ["all-sent", "all-inboxes", "flagged", "snoozed", "all-mail"]);
    assert_eq!(kept.arrangement.closed().count(), 0);
}

#[test]
fn a_preference_kept_in_a_shape_ore_cant_read_starts_at_its_default() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let written = r#"{
        "sidebar.order": 7,
        "sidebar.closed-accounts": [2, "three"],
        "appearance": "sepia",
        "window.panes": "glass",
        "reading.conversation-view": "bubbles",
        "reading.chat-newest-first": "yes",
        "reading.load-remote-content": "yes",
        "sending.undo-send-seconds": 7,
        "app-icon.unread-count": "on",
        "notifications.new-mail": "loudly",
        "shortcuts.single-keys": null,
        "reading.text-scale-percent": "large"
    }"#;
    fs::write(&path, written).unwrap();

    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.arrangement.order(), ["all-inboxes", "flagged", "snoozed", "all-sent", "all-mail"]);
    assert_eq!(kept.arrangement.closed().count(), 0);
    assert_eq!(kept.choices, Choices::DEFAULT);
    assert_eq!(kept.text_scale, TextScale::ACTUAL);
}

#[test]
fn the_text_size_is_there_the_next_time_ore_starts_and_one_between_steps_lands_on_one() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let (mut preferences, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.text_scale, TextScale::ACTUAL, "nothing kept: as written");
    preferences.keep(Preference::TextScale(TextScale::nearest(150)));
    preferences.close();

    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.text_scale.percent(), 150);
    let file = fs::read_to_string(&path).unwrap();
    assert!(file.contains(r#""reading.text-scale-percent": 150"#), "{file}");

    fs::write(&path, r#"{ "reading.text-scale-percent": 137 }"#).unwrap();
    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.text_scale.percent(), 125);
}

#[test]
fn the_calendar_opens_laid_out_as_chosen() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let (mut preferences, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.calendar_view, Kind::default(), "nothing kept: a week");
    assert_eq!(kept.calendar_choices, CalendarChoices::DEFAULT);

    let chosen = CalendarChoices {
        week_start: WeekStart::Saturday,
        weekends: false,
        busy_year: true,
        week_numbers: true,
        working_hours: WorkingHours::new(7, 16),
        second_zone: Some("Asia/Tokyo".to_owned()),
        declined: false,
        dim_past: false,
        hour_height: HourHeight::nearest(80),
    };
    preferences.keep(Preference::CalendarView(Kind::Day));
    for choice in [
        CalendarChoice::WeekStart(chosen.week_start),
        CalendarChoice::Weekends(chosen.weekends),
        CalendarChoice::BusyYear(chosen.busy_year),
        CalendarChoice::WeekNumbers(chosen.week_numbers),
        CalendarChoice::WorkingHours(chosen.working_hours),
        CalendarChoice::SecondZone(chosen.second_zone.clone()),
        CalendarChoice::Declined(chosen.declined),
        CalendarChoice::DimPast(chosen.dim_past),
        CalendarChoice::HourHeight(chosen.hour_height),
    ] {
        preferences.keep(Preference::Calendar(choice));
    }
    preferences.close();

    let (mut preferences, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.calendar_view, Kind::Day);
    assert_eq!(kept.calendar_choices, chosen);
    let file = fs::read_to_string(&path).unwrap();
    let written = [
        r#""calendar.view": "day""#,
        r#""calendar.week-start": "saturday""#,
        r#""calendar.day-start-hour": 7"#,
        r#""calendar.day-end-hour": 16"#,
        r#""calendar.second-zone": "Asia/Tokyo""#,
        r#""calendar.hour-height": 80"#,
    ];
    for kept in written {
        assert!(file.contains(kept), "{kept} in {file}");
    }

    preferences.keep(Preference::Calendar(CalendarChoice::SecondZone(None)));
    preferences.close();
    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.calendar_choices.second_zone, None, "none kept as none");
}

#[test]
fn calendar_choices_kept_in_a_shape_ore_cant_read_start_at_their_default_or_the_nearest() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let written = r#"{
        "calendar.view": "decade",
        "calendar.week-start": "friday",
        "calendar.weekends": "yes",
        "calendar.day-start-hour": 30,
        "calendar.day-end-hour": 2,
        "calendar.second-zone": "",
        "calendar.hour-height": 50
    }"#;
    fs::write(&path, written).unwrap();

    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.calendar_view, Kind::default());
    let choices = kept.calendar_choices;
    assert_eq!(choices.week_start, WeekStart::System);
    assert!(choices.weekends);
    assert_eq!(choices.working_hours, WorkingHours::new(23, 24), "brought within the day, the end after the start");
    assert_eq!(choices.second_zone, None);
    assert_eq!(choices.hour_height.whole(), 48, "the nearer step, the shorter of two as near");
}

#[test]
fn preferences_that_cant_be_written_say_so_once_however_many_changes_fail() {
    let folder = tempfile::tempdir().unwrap();
    // A file where the preferences' folder would be: nothing can be written inside it.
    let blocked = folder.path().join("blocked");
    let (mut preferences, _) = Preferences::start(Prefs::at(blocked.join("prefs.json")), wake());
    fs::write(&blocked, "").unwrap();
    preferences.keep(Preference::Sidebar(vec!["flagged"], Vec::new()));
    preferences.keep(Preference::Sidebar(vec!["all-mail"], Vec::new()));
    preferences.close();

    let why = preferences.failure().expect("it says why");
    assert!(why.starts_with("Ore couldn’t keep your preferences: "), "{why}");
    assert_eq!(preferences.failure(), None);
}

#[test]
fn what_couldnt_be_written_is_once_it_can_be_with_the_next_change_or_as_ore_closes() {
    let folder = tempfile::tempdir().unwrap();
    let blocked = folder.path().join("blocked");
    let path = blocked.join("prefs.json");
    for next in [Some(style("ploy@ore.example", "- Brief")), None] {
        fs::write(&blocked, "").unwrap();
        let (failed, failures) = mpsc::channel();
        let mut writer = Writer { prefs: Prefs::at(&path), unwritten: BTreeMap::new(), failed, wake: wake() };
        for change in [
            Preference::Choice(Choice::SenderLogos(false)),
            Preference::Choice(Choice::SenderLogos(true)),
            Preference::Ai(style("nok@ore.example", "- Formal")),
        ] {
            assert!(writer.run(Job::Keep(change)).is_continue());
        }
        assert_eq!(failures.try_iter().count(), 1, "told once, however many are tried");

        fs::remove_file(&blocked).unwrap();
        let (closes, brief) = if next.is_some() { (false, "- Brief") } else { (true, "") };
        let job = next.map_or(Job::Close(mpsc::channel().0), |style| Job::Keep(Preference::Ai(style)));
        assert_eq!(writer.run(job).is_break(), closes);
        assert_eq!(failures.try_iter().count(), 0);
        let prefs = Prefs::at(&path);
        assert_eq!(prefs.get(SENDER_LOGOS), Some(true), "the later of the two");
        let ai = Kept::read(&prefs).ai;
        assert_eq!((ai.style("nok@ore.example"), ai.style("ploy@ore.example")), ("- Formal", brief));
        fs::remove_dir_all(&blocked).unwrap();
    }
}

#[test]
fn what_ore_cant_read_among_keys_and_styles_costs_the_rest_nothing_and_stays_in_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let written = r#"{
        "shortcuts.keys": { "message.archive": ["y"], "answer.reply": ["hyperspace+r"], "list.next": 7 },
        "ai.styles": { "nok@ore.example": "- Formal", "ploy@ore.example": { "later": "- Brief" } }
    }"#;
    fs::write(&path, written).unwrap();
    let (mut preferences, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.keymap.written().len(), 3);
    assert_eq!(kept.ai.style("nok@ore.example"), "- Formal");

    let mut keymap = kept.keymap;
    keymap.change(KeyChange { name: "message.archive", keys: Some(Keys::single('h')) });
    preferences.keep(Preference::Keymap(keymap));
    preferences.keep(Preference::Ai(style("nok@ore.example", "- Warm")));
    preferences.close();
    let prefs = Prefs::at(&path);
    let held = |key| prefs.get::<BTreeMap<String, Value>>(key).unwrap();
    let unread = Value::Object(vec![("later".to_owned(), "- Brief".into())]);
    assert_eq!(
        held(KEYMAP),
        BTreeMap::from([
            ("message.archive".to_owned(), vec!["h"].into()),
            ("answer.reply".to_owned(), vec!["hyperspace+r"].into()),
            ("list.next".to_owned(), 7.into()),
        ])
    );
    let styles = [("nok@ore.example".to_owned(), "- Warm".into()), ("ploy@ore.example".to_owned(), unread)];
    assert_eq!(held(AI_STYLES), BTreeMap::from(styles));
}

#[test]
fn a_file_that_cant_be_read_is_told_of_once_with_where_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let start = || Preferences::start(Prefs::at(&path), wake());
    assert_eq!(start().0.failure(), None, "none yet, as Ore first opens");

    fs::write(&path, "{ \"appearance\": \"dark\"").unwrap();
    let (mut preferences, kept) = start();
    assert_eq!(kept.choices, Choices::DEFAULT);
    let why = preferences.failure().expect("it says so");
    assert!(why.starts_with("Ore couldn’t read your preferences") && why.contains("prefs.json.bad"), "{why}");
    assert_eq!(preferences.failure(), None);
    preferences.keep(Preference::Choice(Choice::SenderLogos(false)));
    preferences.close();
    assert_eq!(start().0.failure(), None, "it holds what was kept since");

    // A folder where the file would be can't be read as one.
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(start().0.failure().is_some());
}

#[test]
fn the_window_says_that_the_preferences_couldnt_be_read_as_it_opens() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    fs::write(&path, "dark, please").unwrap();
    let outside = Outside { prefs: Prefs::at(&path), ..Outside::memory(Arc::new(FakeWeb::default()), None) };
    let (mut rt, woken) = window(App::on_file(folder.path().join("Mail.sqlite"), outside));
    settle(&mut rt, &woken);
    let told = said(&rt);
    assert!(told.iter().any(|says| says.starts_with("Ore couldn’t read your preferences")), "{told:?}");
}

#[test]
fn closing_twice_waits_once() {
    let (mut preferences, _) = Preferences::start(Prefs::memory(), wake());
    preferences.close();
    preferences.close();
    // Closed, a change goes nowhere and nothing waits for it.
    preferences.keep(Preference::Sidebar(vec!["flagged"], Vec::new()));
    assert_eq!(preferences.failure(), None);
}

#[test]
fn how_the_assistant_is_set_up_is_there_the_next_time_ore_starts_and_never_its_key() {
    use ore_ai::{Change, Provider, Setup};

    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let (mut preferences, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.ai, Setup::default(), "off until the person chooses a provider");
    let changes = [
        Change::Provider(Some(Provider::Compatible)),
        Change::Endpoint("http://localhost:11434/v1".to_owned()),
        Change::Model(Provider::Compatible, "llama".to_owned()),
        Change::Model(Provider::Claude, "claude".to_owned()),
        Change::Key(Provider::Claude, true),
    ];
    let mut expected = Setup::default();
    for change in changes {
        expected.apply(change.clone());
        preferences.keep(Preference::Ai(change));
    }
    preferences.close();
    assert_eq!(preferences.failure(), None);

    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.ai, expected);
    let written = fs::read_to_string(&path).unwrap();
    assert!(written.contains("\"ai.claude.key\": true") || written.contains("\"ai.claude.key\":true"), "{written}");

    let (mut preferences, _) = Preferences::start(Prefs::at(&path), wake());
    preferences.keep(Preference::Ai(Change::Provider(None)));
    preferences.close();
    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.ai.provider, None, "turned off");
    assert_eq!(kept.ai.model(Provider::Claude), "claude", "each provider's model stays for another time");
}

#[test]
fn the_persons_language_and_how_they_write_are_there_the_next_time_ore_starts() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let (mut preferences, _) = Preferences::start(Prefs::at(&path), wake());
    let changes = [
        Change::Language(Some(Language::Thai)),
        style("Nok@example.com", "- Brief and warm"),
        style("nok@ore.example", "- Formal"),
        style("nok@ore.example", "- Formal, signs as Nok"),
    ];
    let mut expected = Setup::default();
    for change in changes {
        expected.apply(change.clone());
        preferences.keep(Preference::Ai(change));
    }
    preferences.close();
    assert_eq!(preferences.failure(), None);

    let (mut preferences, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.ai, expected);
    assert_eq!(kept.ai.language, Some(Language::Thai));
    assert_eq!(kept.ai.style("nok@example.com"), "- Brief and warm");
    assert_eq!(kept.ai.style("NOK@ore.example"), "- Formal, signs as Nok");

    preferences.keep(Preference::Ai(Change::Language(None)));
    preferences.keep(Preference::Ai(style("nok@example.com", "")));
    preferences.close();
    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.ai.language, None, "follows the mail again");
    assert_eq!(kept.ai.style("nok@example.com"), "", "a guide emptied is kept no longer");
    assert_eq!(kept.ai.style("nok@ore.example"), "- Formal, signs as Nok");
}

#[test]
fn the_tabs_and_their_panes_are_there_the_next_time_ore_starts() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let (mut preferences, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.workspace.restored().tabs().len(), 1, "nothing kept: one tab, as Ore first opens");

    let mut workspace = Workspace::default();
    workspace.open(Shows::Chat);
    workspace.open_tab(&[Shows::Calendar], Place::default(), Place::default());
    let tabs = KeptWorkspace::of(&workspace, &Place::default());
    preferences.keep(Preference::Workspace(tabs.clone()));
    preferences.close();

    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.workspace, tabs);
    let file = fs::read_to_string(&path).unwrap();
    assert!(file.contains(r#""shows": "calendar""#), "each pane by its name: {file}");

    fs::write(&path, r#"{ "window.tabs": "both" }"#).unwrap();
    let (_, kept) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(kept.workspace, KeptWorkspace::default(), "in a shape Ore can't read: as it first opens");
}

#[test]
fn the_window_and_tabs_an_earlier_ore_kept_read_back() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    // As an Ore that kept them through serde wrote them: tuples as arrays, none as null.
    let earlier = r#"{
        "window.frame": {
            "position": [120, 80], "content_position": [120, 108], "content_size": [1280, 800],
            "scale": 2.0, "maximized": false, "full_screen": false,
            "restore": null, "display": [[0, 0], [1728, 1117]], "work_area": [[0, 38], [1728, 1079]]
        },
        "window.tabs": {
            "tabs": [
                { "panes": [{ "shows": "list", "share": 0.4, "minimized": false }], "scope": "flagged", "open": null },
                { "panes": [{ "shows": "calendar", "share": 1.0, "minimized": true }], "scope": "mailbox:7", "open": 42 }
            ],
            "shown": 1
        }
    }"#;
    fs::write(&path, earlier).unwrap();

    let (mut preferences, kept) = Preferences::start(Prefs::at(&path), wake());
    let frame = kept.layout.frame.expect("the frame reads back");
    let workspace = kept.workspace.clone().restored();
    assert_eq!(workspace.tabs().len(), 2);
    assert_eq!(workspace.shown_at(), 1);

    preferences.keep(Preference::Layout(kept.layout));
    preferences.keep(Preference::Workspace(kept.workspace.clone()));
    preferences.close();
    let (_, again) = Preferences::start(Prefs::at(&path), wake());
    assert_eq!(again.layout.frame, Some(frame), "written back as read");
    assert_eq!(again.workspace, kept.workspace);
}
