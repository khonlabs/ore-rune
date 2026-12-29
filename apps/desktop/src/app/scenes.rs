//! The named states `--snap --scene` renders the window in, each built on the demo.

use std::path::PathBuf;
use std::sync::Arc;

use ore_core::adding::{Field, Kind, NotSignedIn, Offer, Service};
use ore_core::chat::{ChatOrder, ConversationView};
use ore_core::selection::Event;
use ore_core::{
    Account, AccountId, Action, Answer, Directory, MailIntent, MailStore, MailboxId, MailboxRole, MessageId,
    Organization, Protocol, Provider, Scope, SenderAlias, ServerError, fixture,
};
use ore_feature_accounts as accounts;
use ore_feature_calendar::Kind as CalendarView;
use ore_feature_message_list as message_list;
use ore_feature_outbox::{Outbox, Question};
use ore_feature_reader as reader;
use ore_feature_settings::{self as settings, Page};
use ore_feature_sidebar::Arrangement;
use ore_sync::demo::DemoServer;
use ore_sync::{Kept, Syncing};
use ore_ui::format;
use ore_ui::prose::TextScale;
use rune::PointerPress;
use rune_notify::Permission;

use super::accent::AlwaysChosen;
use super::notify::MemoryNotifier;
use super::sync::{Providers, Syncs, demo};
use super::{App, DemoLinks, DemoUpdates, MAIL_FILE, Mail, Notice, Unopened, stamp};

mod adding;
mod assistant;
mod calendar;
mod composing;
mod files;
mod listing;
mod reconnecting;
mod scheduled;
mod workspace;

use calendar::{
    scene_add_calendar, scene_calendar, scene_calendar_settings, scene_delete_series, scene_details, scene_details_in,
    scene_follow_calendars, scene_read_calendars, scene_refused, scene_search_options,
};
use composing::{scene_draft, scene_outbox, scene_unsaved, scene_unsettled};

/// A named state for headless snapshots: its name, and how it changes the launch state.
pub(crate) type Scene = (&'static str, fn(&mut App));

/// `--snap out.png --scene reading` renders the window in that state. What ships has none, as it has no demo
/// to build them on ([`super::asks_for_demo`]).
pub(crate) const SCENES: &[Scene] = if cfg!(any(debug_assertions, test)) { ALL } else { &[] };

const ALL: &[Scene] = &[
    ("reading", scene_open_first),
    // …in the accent the person chose in System Settings, in place of ember.
    ("reading-accent", |s: &mut App| {
        s.follow_accent(Arc::new(AlwaysChosen));
        scene_open_first(s);
    }),
    // The design conversation as a chat: Ploy's bubbles on the left, the person's on the right.
    ("reading-chat", |s: &mut App| {
        s.make_choice(settings::Choice::ConversationView(ConversationView::Chat));
        scene_reading(s, fixture::WORK_INBOX);
    }),
    // …oldest first, as a chat app has it: the newest at the foot, the person's answer over it.
    ("reading-chat-oldest-first", |s: &mut App| {
        s.make_choice(settings::Choice::ConversationView(ConversationView::Chat));
        s.make_choice(settings::Choice::ChatOrder(ChatOrder::OldestFirst));
        scene_reading(s, fixture::WORK_INBOX);
    }),
    // The design answer with what it trims shown: the message it quotes under the three dots
    // that stood in its place, Ploy's sign-off under that.
    ("reading-trimmed", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        if let Some(open) = s.selection.open() {
            s.reader.turn_trimmed(open);
        }
    }),
    // …and as a chat, in the open message's bubble.
    ("reading-chat-trimmed", |s: &mut App| {
        s.make_choice(settings::Choice::ConversationView(ConversationView::Chat));
        scene_reading(s, fixture::WORK_INBOX);
        if let Some(open) = s.selection.open() {
            s.reader.turn_trimmed(open);
        }
    }),
    // The design conversation summed up by the assistant, in a card above it; then its newest
    // message alone, in a card above what that says.
    ("reading-summary", assistant::summed),
    ("reading-summary-message", assistant::message_summed),
    // …and read in English, each of Ploy's messages translated where it stands.
    ("reading-translated", assistant::translated),
    // The assistant's chat beside it, then asked to draft a reply.
    ("assistant", assistant::beside),
    ("assistant-chat", assistant::drafted),
    // …and other mail added to what it reads, a mention finding more.
    ("assistant-adding", assistant::adding),
    // …and a file that came with the conversation, a mention offering its others.
    ("assistant-files", assistant::files),
    // …and the chats kept, listed to go back to one.
    ("assistant-history", assistant::history),
    // …and a message carried out of the list, held over the panel that takes it.
    ("assistant-taking", assistant::taking),
    // A new tab, then several panes side by side in one, and two of those put away.
    ("new-tab", workspace::new_tab),
    ("tabs-menu", workspace::tabs_menu),
    ("settings-tabs", workspace::settings_tabs),
    ("without-tabs", workspace::without_tabs),
    ("side-by-side", workspace::side_by_side),
    // The panes joined edge to edge, a line between, as Settings › Panes offers.
    ("reading-joined", workspace::joined),
    ("settings-joined", workspace::settings_joined),
    ("side-by-side-joined", workspace::side_by_side_joined),
    ("minimized", workspace::minimized),
    // Mail that came with files, their names long and short: one, ten, forty with the first of them
    // showing and then all; ten read larger, and ten in a chat's bubble.
    ("reading-file", files::one),
    ("reading-files", files::ten),
    ("reading-files-many", files::forty),
    ("reading-files-all", files::forty_shown),
    ("reading-files-bigger-text", files::ten_larger),
    ("reading-files-chat", files::in_a_bubble),
    // …and a message whose server says only that it has some, and couldn't give it.
    ("reading-files-offline", files::offline),
    // An answer the person scheduled on Gmail, in its conversation: it waits to be sent there.
    ("reading-scheduled", scheduled::reading),
    ("reading-scheduled-chat", scheduled::reading_as_chat),
    // A message carried out of the list, held over the folder it is filed in when let go: the card
    // under the pointer is the pointer's own, so a snapshot has none.
    ("filing", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_INBOX);
        let other = message_list::rows(s)[1];
        message_list::carry(s, other);
        s.arrangement.hold_over(fixture::RECEIPTS);
    }),
    // All Inboxes as Ore opens on it: nothing chosen, the list across the whole width.
    ("browsing", |_: &mut App| {}),
    ("reading-compact", listing::compact_reading),
    ("browsing-compact", listing::compact),
    // A newsletter designed as a page: cards, figures side by side, a table, a button; in its own
    // dark theme when Ore is dark.
    ("reading-designed", |s: &mut App| {
        s.open_scope(Scope::Mailbox(fixture::PERSONAL_INBOX));
        scene_open_titled(s, "This week in Rust: faster incremental builds");
    }),
    // Thai, written without spaces between its words: its lines break between them.
    ("reading-thai", |s: &mut App| {
        s.open_scope(Scope::Mailbox(fixture::PERSONAL_INBOX));
        scene_open_titled(s, "ใบแจ้งค่าบริการประจำเดือนพฤศจิกายน");
    }),
    ("empty", |s: &mut App| s.open_scope(Scope::Mailbox(fixture::WORK_TRASH))),
    // The mail file couldn't be opened.
    ("failed", |s: &mut App| {
        s.store.replace(MailStore::new());
        s.mail = Mail::Unopened(scene_unopened());
    }),
    // …and the person asked to start over.
    ("start-over", |s: &mut App| {
        s.store.replace(MailStore::new());
        s.mail = Mail::ConfirmingStartOver(scene_unopened());
    }),
    // Another Ore has the mail file open.
    ("in-use", |s: &mut App| {
        s.store.replace(MailStore::new());
        s.mail = Mail::InUse(scene_unopened().path);
    }),
    // The sidebar as the person arranged it: Flagged first, the work account closed.
    ("arranged", |s: &mut App| {
        let order = ["flagged", "all-inboxes"].map(str::to_owned);
        s.arrangement = Arrangement::restore(&order, [fixture::WORK]);
        s.open_scope(Scope::Flagged);
    }),
    // Reading with the sidebar hidden: its toggle where it was, the toolbar's controls past it.
    ("sidebar-hidden", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        s.sidebar.toggle();
    }),
    // Reading in Ore's narrowest window, the sidebar folded away and called up over the list:
    // snapshot it 720 points wide (`--size 720x760`). Wider, the sidebar docks.
    ("sidebar-floating", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        s.window_width = crate::MIN_SIZE.0;
        s.floating_sidebar.peek();
    }),
    // Settings, open on General.
    ("settings", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        s.settings.open();
    }),
    // General on a Mac, where Mail opens email links until Ore is made the default.
    ("settings-mail-app", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        s.offer_mail_app(Arc::new(DemoLinks::default()));
        s.settings.open();
    }),
    // General with a newer Ore downloaded, ready to go in: its row is at the foot of the page.
    ("settings-updates", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        s.offer_updates(DemoUpdates::start);
        s.check_for_updates();
        s.settings.open();
    }),
    // The mail with a newer Ore downloaded, ready to go in: Restart to Update at the foot of the
    // sidebar, over the way to add an account and the gear.
    ("update-ready", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        s.offer_updates(DemoUpdates::start);
        s.check_for_updates();
    }),
    // General where the person turned Ore's notifications off in the system's settings.
    ("settings-notifications-off", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        s.notify_through(Arc::new(MemoryNotifier::allowing(Permission::Denied)));
        s.settings.open();
    }),
    // Settings on Calendar: how weeks and days are laid out, a second zone, declined events.
    ("settings-calendar", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        s.settings.open();
        s.settings.show(Page::Calendar);
    }),
    // Settings on AI, before the person chooses a provider.
    ("settings-ai", |s: &mut App| s.set_up_assistant()),
    // …Claude chosen, its key kept and its models listed; then how the person writes learned.
    ("settings-ai-claude", assistant::settings_claude),
    ("settings-ai-style", assistant::styled),
    // …a server on this computer that speaks OpenAI's API, asked without a key.
    ("settings-ai-compatible", assistant::settings_compatible),
    // Settings on Shortcuts: every key, single keys on.
    ("settings-shortcuts", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        s.settings.open();
        s.settings.show(Page::Shortcuts);
    }),
    // Settings on Accounts: each account, to open and to put in order.
    ("settings-accounts", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        s.settings.open();
        s.settings.show(Page::Accounts);
    }),
    // The work account in Settings: its names, the addresses Gmail lets it send as and its
    // signature.
    ("settings-account", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        let listed = vec![SenderAlias::new("nok@chaiyo.example"), SenderAlias::new("team@ore.example")];
        s.store.list_senders(fixture::WORK, listed).ok();
        scene_account(s);
    }),
    // The personal account in Settings, whose password Ore keeps and can be given a new one.
    ("settings-icloud-account", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_INBOX);
        s.settings.open();
        if let Some(personal) = s.store.account(fixture::PERSONAL) {
            s.settings.open_account(personal);
        }
    }),
    // The question before the work account is removed, with what it would lose that is here alone.
    ("remove-account", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        scene_outbox(s);
        if let Some(draft) = scene_draft(s, "Offsite agenda", "team@ore.example")
            && let Err(err) = s.store.save_draft(draft, None, stamp(format::now()))
        {
            s.report(err);
        }
        scene_account(s);
        settings::ask_to_remove_account(s);
    }),
    // The question before a personal Outlook account is removed, offering the page where the person
    // ends Ore's access to it, which Ore can't end itself.
    ("remove-outlook-account", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        let Some(outlook) = scene_outlook_account(s) else { return };
        s.settings.open();
        s.settings.open_account(&outlook);
        settings::ask_to_remove_account(s);
    }),
    // A search, its words found in bodies too, each row showing where.
    ("search", |s: &mut App| message_list::search_for(s, "providers")),
    // A search that finds mail by what its files are called: each row names its file.
    ("search-files", |s: &mut App| message_list::search_for(s, "pdf")),
    // Spam with a link that misleads and a picture on the web, both held back.
    ("junk", |s: &mut App| scene_reading(s, fixture::WORK_SPAM)),
    // A conversation opened up in full, its open message flagged.
    ("conversation", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        let Some(open) = s.selection.open() else { return };
        if let Err(err) = s.store.apply(&MailIntent::one(Action::Flag(true), open), format::now()) {
            s.report(err);
        }
        reader::expand_all(s, true);
    }),
    // What the open message says set larger, as ⌘+ sets it, the list beside it as it was.
    ("bigger-text", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        s.scale_text(TextScale::nearest(150));
    }),
    // Three messages chosen together, the reader showing them as a stack.
    ("several", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_INBOX);
        s.choose(Event::ExtendBy(2));
    }),
    // The context menu of a row other than the open one, which it outlines, opened over it.
    ("menu", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_INBOX);
        if let Some(second) = message_list::rows(s).get(1).copied() {
            reader::open_menu(s, second, PointerPress { x: 600.0, y: 170.0 });
        }
    }),
    // The menu of a picture a message carries, shown in its page.
    ("picture-menu", files::picture_menu),
    // The mailboxes a message can be moved to, a folder within a folder among them.
    ("move-to", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_INBOX);
        reader::ask(s, reader::Command::MoveTo);
    }),
    // What went wrong, and what a change did with the way to take it back.
    ("notices", |s: &mut App| {
        s.tell("Couldn’t save your changes: disk full. Ore keeps them and tries again.".to_owned());
        scene_reading(s, fixture::PERSONAL_INBOX);
        if let Some(open) = s.selection.open() {
            s.perform(MailIntent::one(Action::Archive, open));
        }
    }),
    // A file that came once the person had gone on to other mail.
    ("file-ready", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_INBOX);
        s.notices.say(Notice::ready("site-photos.zip".to_owned(), PathBuf::from("site-photos.zip")));
    }),
    // The question before a file that isn't what its sender says opens: the spam's page sent as
    // a PDF.
    ("open-file", |s: &mut App| {
        scene_reading(s, fixture::WORK_SPAM);
        let Some(open) = s.selection.open() else { return };
        let files: Vec<String> =
            s.store.message(open).map(|m| m.files().map(|f| f.part.clone()).collect()).unwrap_or_default();
        if let Some(part) = files.first() {
            reader::ask_before_opening(s, open, part);
        }
    }),
    // The open message deleted from the store while it was open, as from another device.
    ("message-gone", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_INBOX);
        let Some(open) = s.selection.open() else { return };
        for action in [Action::Trash, Action::DeleteForever] {
            if let Err(err) = s.store.apply(&MailIntent::one(action, open), format::now()) {
                s.report(err);
            }
        }
    }),
    // The question before a message in Trash is deleted for good.
    ("delete-forever", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_TRASH);
        reader::ask(s, reader::Command::DeleteForever);
    }),
    // A new message, its composer in the corner.
    ("compose", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_INBOX);
        s.new_message();
    }),
    // …its writing assistant open, the keyboard in it.
    ("compose-assist", assistant::writing),
    // …with a few files of different kinds.
    ("compose-files", |s: &mut App| composing::with_files(s, 5, 400_000)),
    // …with more files than show at once, and more than its account takes in one message.
    ("compose-files-many", |s: &mut App| composing::with_files(s, 40, 40_000)),
    // …with a picture among its words.
    ("compose-picture", composing::with_picture),
    // …going on with a draft that has left Drafts since, sent from the person's phone say.
    ("compose-draft-left", composing::draft_left),
    // …from an address its account sends from no more.
    ("compose-from-gone", composing::from_gone),
    // …scheduled, and taken back to be changed.
    ("compose-taken-back", composing::taken_back),
    // …sent again though it may have gone already.
    ("compose-sent-again", composing::sent_again),
    // A reply to everyone the open message went to, quoting it, beside a new message minimized,
    // with a notice keeping clear of them.
    ("reply", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        s.new_message();
        reader::answer(s, Answer::ReplyAll);
        s.tell("Couldn’t keep your draft: disk full.".to_owned());
    }),
    // A forward, carrying the original's file.
    ("forward", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        reader::answer(s, Answer::Forward);
    }),
    // …and one whose file can't be had, saying so.
    ("forward-incomplete", composing::forward_incomplete),
    // A reply just sent, held a moment beside the notice that takes it back.
    ("sending", composing::sending),
    // …and what is said of those that went, haven't gone yet, and can't.
    ("sent", composing::told_of),
    // …and Ore quitting, which waits until it has gone.
    ("quit-waits", composing::quitting),
    // …and Ore quitting with messages that can't go yet, asking whether to.
    ("quit-asks", composing::quitting_unsent),
    // The Outbox open at the sidebar's foot: a message refused, one that may have arrived, a draft
    // the demo account's server refused to keep, a message Ore is finding out about, and one waiting
    // for its next try.
    ("outbox", |s: &mut App| {
        scene_demo_account(s, None, Here::Newest);
        s.arrangement = Arrangement::restore(&[], []);
        scene_reading(s, fixture::WORK_INBOX);
        scene_outbox(s);
        scene_unsaved(s);
        scene_unsettled(s);
        s.outbox = Outbox::Open;
    }),
    // The question before a message that may have arrived is sent again.
    ("send-again", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        if let Some(&(_, lost)) = scene_outbox(s).iter().find(|(maybe_sent, _)| *maybe_sent) {
            s.outbox = Outbox::Asking(Question::SendAgain(lost));
        }
    }),
    // The calendar on this week, the demo account's calendars read; today alone; this month, and
    // with today's events listed beside it; this year, and with today listed beside it; the four
    // weeks from today as a list.
    ("calendar-week", |s: &mut App| scene_calendar(s, CalendarView::Week)),
    // …in the accent the person chose: today and the time now in it.
    ("calendar-week-accent", |s: &mut App| {
        s.follow_accent(Arc::new(AlwaysChosen));
        scene_calendar(s, CalendarView::Week);
    }),
    ("calendar-day", |s: &mut App| scene_calendar(s, CalendarView::Day)),
    ("calendar-month", |s: &mut App| scene_calendar(s, CalendarView::Month)),
    ("calendar-month-day", |s: &mut App| {
        scene_calendar(s, CalendarView::Month);
        let browsing = s.calendar.half.browsing_mut();
        browsing.list_day(browsing.today());
    }),
    ("calendar-year", |s: &mut App| scene_calendar(s, CalendarView::Year)),
    // …each day shaded by how busy it is, as chosen in Settings › Calendar.
    ("calendar-year-busy", |s: &mut App| {
        s.make_calendar_choice(ore_feature_calendar::CalendarChoice::BusyYear(true));
        scene_calendar(s, CalendarView::Year);
    }),
    ("calendar-year-day", |s: &mut App| {
        scene_calendar(s, CalendarView::Year);
        let browsing = s.calendar.half.browsing_mut();
        browsing.list_day(browsing.today());
    }),
    ("calendar-schedule", |s: &mut App| scene_calendar(s, CalendarView::Schedule)),
    ("calendar-schedule-details", |s: &mut App| scene_details_in(s, CalendarView::Schedule, "planning")),
    // Go to Date…'s month, hanging under the week's title.
    ("calendar-go-to-date", |s: &mut App| {
        scene_calendar(s, CalendarView::Week);
        s.calendar.half.open_go_to_date();
    }),
    // The details of the demo account's design review, hanging beside it in its week; of the
    // planning it is invited to and hasn't answered, Going? asked at their foot.
    ("calendar-details", |s: &mut App| scene_details(s, "review")),
    ("calendar-details-invitation", |s: &mut App| scene_details(s, "planning")),
    // The review's title changed to what its service refused, the ways out in its details.
    ("calendar-details-unsaved", scene_refused),
    // The editor beside the week: a new event, today at the next half hour on the demo account's
    // own calendar; the design review being changed, its details closed for it.
    ("calendar-editor-new", |s: &mut App| {
        scene_calendar(s, CalendarView::Week);
        ore_feature_calendar::new_event(s);
    }),
    ("calendar-editor-edit", |s: &mut App| {
        scene_details(s, "review");
        ore_feature_calendar::edit_picked(s);
    }),
    // Custom… over the new event: weekly on today's weekday until another way is built.
    ("calendar-editor-custom-repeat", |s: &mut App| {
        scene_calendar(s, CalendarView::Week);
        ore_feature_calendar::new_event(s);
        ore_feature_calendar::custom_repeat(s);
    }),
    // The new event's guests field, "ore" typed: the people it could mean, under it, those met on events first.
    ("calendar-editor-guests", |s: &mut App| {
        scene_calendar(s, CalendarView::Week);
        ore_feature_calendar::new_event(s);
        ore_feature_calendar::type_guests(s, "ore");
    }),
    // Find a Time over the design review being changed: the person's day and each guest's, Ploy's
    // and Mika's as their calendars shared with the account tell its service, Anan's not shared;
    // the first times everyone is free, under them.
    ("calendar-find-a-time", |s: &mut App| {
        scene_details(s, "review");
        scene_follow_calendars(s);
        ore_feature_calendar::edit_picked(s);
        ore_feature_calendar::find_time(s);
    }),
    // Dragging in the week: the design review carried to the next day, half an hour later, faint
    // where it was and its ghost where letting go would land it; its end carried 45 minutes on; a
    // new event drawn across the afternoon two days after it.
    ("calendar-drag-move", |s: &mut App| {
        scene_details(s, "review");
        ore_feature_calendar::carry_picked(s, 1, 30);
    }),
    ("calendar-drag-end", |s: &mut App| {
        scene_details(s, "review");
        ore_feature_calendar::stretch_picked(s, 45);
    }),
    ("calendar-drag-draw", |s: &mut App| {
        scene_details(s, "review");
        let day = s.calendar.half.browsing().anchor().saturating_add(jiff::Span::new().days(2));
        s.calendar.half.browsing_mut().pick(None);
        ore_feature_calendar::draw_across(s, day, 13 * 60, 14 * 60 + 30);
    }),
    // A press on the week's Thursday at 13:00: the new event in the quick editor, hanging from it.
    ("calendar-quick-new", |s: &mut App| {
        scene_calendar(s, CalendarView::Week);
        let day = s.calendar.half.browsing().page().first().saturating_add(jiff::Span::new().days(3));
        ore_feature_calendar::place_at(s, day, 13 * 60);
    }),
    // Quick Event under the toolbar's +: a sentence, and the title and time it makes.
    ("calendar-quick-event", |s: &mut App| {
        scene_calendar(s, CalendarView::Week);
        ore_feature_calendar::type_quick_event(s, "Lunch with Mai tomorrow at noon");
    }),
    // Quick Event in Thai.
    ("calendar-quick-event-thai", |s: &mut App| {
        scene_calendar(s, CalendarView::Week);
        ore_feature_calendar::type_quick_event(s, "ประชุมทีม วันจันทร์หน้า บ่าย 2 ถึง 4 โมงเย็น");
    }),
    // Dragging in the month: the design review carried a week and a day on.
    ("calendar-drag-month", |s: &mut App| {
        scene_details_in(s, CalendarView::Month, "review");
        ore_feature_calendar::carry_picked(s, 8, 0);
    }),
    // Deleting this week's 1:1, one of a series the demo account called with a guest: which of its
    // events goes is asked first.
    ("calendar-delete-series", scene_delete_series),
    // The settings of the holidays the demo account follows, over the week: its name, its colour
    // among its service's, its notifications and taking it off the list; then that asked first.
    ("calendar-settings", |s: &mut App| scene_calendar_settings(s, false)),
    ("calendar-settings-remove", |s: &mut App| scene_calendar_settings(s, true)),
    // Add Calendar over the week, a colleague's address typed in it; then an ID the demo account's
    // calendar service doesn't know, asked for and refused.
    ("add-calendar", |s: &mut App| scene_add_calendar(s, "ploy@ore.example", false)),
    ("add-calendar-refused", |s: &mut App| scene_add_calendar(s, "someone@demo.example", true)),
    // The events a search finds in place of the page, and a search that finds none.
    ("calendar-search", |s: &mut App| {
        scene_calendar(s, CalendarView::Week);
        s.calendar.half.search_for("ploy");
    }),
    // Search Options under the button beside the field, holding the search for Ploy.
    ("calendar-search-options", scene_search_options),
    ("calendar-search-none", |s: &mut App| {
        scene_calendar(s, CalendarView::Week);
        s.calendar.half.search_for("quokka");
    }),
    // The demo account's calendar service searched too: the kickoff two years back, older than Ore
    // keeps, found there.
    ("calendar-search-older", |s: &mut App| {
        scene_calendar(s, CalendarView::Week);
        s.syncs.follow_calendars(&s.store, &mut s.calendars, format::now());
        s.calendar.half.search_for("kickoff");
        s.search_calendar_services(&["kickoff".to_owned()]);
    }),
    // The demo account kept in step with its server, its welcome downloaded on opening.
    ("demo-account", |s: &mut App| {
        scene_demo_account(s, None, Here::All);
        scene_demo_reading(s, MailboxRole::Inbox, "Welcome to your demo account");
    }),
    // The sprint review the demo account's mail invites it to: its card above the message, the copy
    // on the account's calendar not answered yet.
    ("reading-invitation", |s: &mut App| {
        scene_demo_account(s, None, Here::Newest);
        scene_read_calendars(s);
        scene_demo_reading(s, MailboxRole::Inbox, "Invitation: Sprint review, Thu 14:00");
    }),
    // Its server out of reach: the mark beside its name, and a message that couldn't download.
    ("offline", |s: &mut App| {
        scene_demo_account(s, Some(ServerError::Unavailable("The server can’t be reached.".to_owned())), Here::All);
        scene_demo_reading(s, MailboxRole::Archive, "Welcome aboard!");
    }),
    // Its older mail on its way: the places of its rows under the newest (settled, it has come).
    ("older-mail-coming", listing::older_mail_coming),
    ("older-mail-coming-compact", listing::older_mail_coming_compact),
    // Its server out of reach before its older mail was read: why under the newest, and Try Again.
    ("older-mail", |s: &mut App| {
        scene_demo_account(s, Some(ServerError::Unavailable("The server can’t be reached.".to_owned())), Here::Newest);
        scene_demo_mailbox(s, MailboxRole::Sent);
    }),
    // The same, in a mailbox whose mail is all older than what was read: why, in place of its mail.
    ("older-mail-empty", |s: &mut App| {
        scene_demo_account(s, Some(ServerError::Unavailable("The server can’t be reached.".to_owned())), Here::Newest);
        scene_demo_mailbox(s, MailboxRole::Archive);
    }),
    // A search for the leases, all older than what the demo account's first pass read: only its
    // server finds them, and Ore keeps them from then on.
    ("server-search", |s: &mut App| scene_server_search(s, None)),
    // The same, its server out of reach: why, and Try Again.
    ("server-search-failed", |s: &mut App| {
        scene_server_search(s, Some(ServerError::Unavailable("The server can’t be reached.".to_owned())));
    }),
    // Its server turning down the password: nothing more is asked of it until the person signs in.
    ("sign-in", |s: &mut App| {
        let refused = ServerError::SignInRefused("The server turned down the password.".to_owned());
        scene_demo_account(s, Some(refused), Here::All);
        scene_demo_reading(s, MailboxRole::Archive, "Lease renewal for 2027");
    }),
    // …an account signed in on Google's page, whose sign-in Google took back: Reconnect….
    ("reconnect", reconnecting::reading),
    // …its page in Settings, saying why.
    ("settings-reconnect", reconnecting::settings),
    // Before any account: the welcome, with the way to add each kind.
    ("welcome", |s: &mut App| s.store.replace(MailStore::new())),
    // Add Account over the welcome, an iCloud Mail address and its app-specific password entered.
    ("add-account", |s: &mut App| {
        s.store.replace(MailStore::new());
        adding::icloud(s);
    }),
    // Add Account for any other provider's servers, over the mail.
    ("add-account-other", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        accounts::add(s, Offer::Password(Kind::Imap));
        adding::enter(
            s,
            &[
                (Field::Name, "Nok Chaiyo"),
                (Field::Email, "nok@fastmail.example"),
                (Field::Password, "correct horse battery"),
                (Field::Host(Protocol::Imap), "imap.fastmail.example"),
                (Field::Host(Protocol::Smtp), "smtp.fastmail.example"),
            ],
        );
    }),
    // …signing in with the iCloud Mail address.
    ("signing-in", |s: &mut App| {
        s.store.replace(MailStore::new());
        adding::icloud(s);
        adding::signing_in(s);
    }),
    // …and iCloud Mail turning the password down.
    ("sign-in-refused", |s: &mut App| {
        s.store.replace(MailStore::new());
        adding::icloud(s);
        if let Some(trial) = adding::signing_in(s) {
            let refused = ServerError::SignInRefused("Authentication failed.".to_owned());
            let why = trial.why_not(&NotSignedIn { protocol: Protocol::Imap, error: refused });
            accounts::step(&mut s.account_sheet, accounts::Event::SignedIn(Err(why)));
        }
    }),
    // Password Required for the personal account, whose servers turned its password down.
    ("password-required", |s: &mut App| {
        scene_reading(s, fixture::PERSONAL_INBOX);
        accounts::renew(s, fixture::PERSONAL);
        adding::enter(s, &[(Field::Password, "abcd-efgh-ijkl-mnop")]);
    }),
    // Add Account on Gmail, over the welcome: the person signs in on Google's page.
    ("add-account-gmail", |s: &mut App| {
        s.store.replace(MailStore::new());
        accounts::add(s, Offer::Web(Service::Google));
    }),
    // Add Account on Gmail with an app password, over the welcome: the address and the password
    // entered as Google shows it.
    ("add-account-gmail-password", |s: &mut App| {
        s.store.replace(MailStore::new());
        adding::gmail_password(s);
    }),
    // …and Google turning the password down.
    ("gmail-password-refused", |s: &mut App| {
        s.store.replace(MailStore::new());
        adding::gmail_password(s);
        if let Some(trial) = adding::signing_in(s) {
            let refused = ServerError::SignInRefused("[AUTHENTICATIONFAILED] Invalid credentials".to_owned());
            let why = trial.why_not(&NotSignedIn { protocol: Protocol::Imap, error: refused });
            accounts::step(&mut s.account_sheet, accounts::Event::SignedIn(Err(why)));
        }
    }),
    // …Google's page open in the browser, Ore waiting for the person to sign in there.
    ("gmail-in-browser", |s: &mut App| {
        s.store.replace(MailStore::new());
        accounts::add(s, Offer::Web(Service::Google));
        adding::signing_in(s);
        let page = "https://accounts.google.com/o/oauth2/v2/auth".to_owned();
        accounts::page_opened(s, page, Ok(()));
    }),
    // Add Account on Outlook: the person signs in on Microsoft's page.
    ("add-account-outlook", |s: &mut App| {
        s.store.replace(MailStore::new());
        accounts::add(s, Offer::Web(Service::Microsoft));
    }),
    // Sign In Required for the work account, whose sign-in Google took back.
    ("sign-in-required", |s: &mut App| {
        scene_reading(s, fixture::WORK_INBOX);
        accounts::renew(s, fixture::WORK);
    }),
];

/// The mail file the `failed` and `start-over` scenes couldn't open.
fn scene_unopened() -> Unopened {
    let path = PathBuf::from("~/.local/share/com.khonlabs.ore").join(MAIL_FILE);
    let why = format!("Ore couldn’t open {}: file is not a database. Ore left the file as it was.", path.display());
    Unopened { path, why }
}

/// Opens `mailbox` and its first message, for a scene.
fn scene_reading(s: &mut App, mailbox: MailboxId) {
    s.open_scope(Scope::Mailbox(mailbox));
    scene_open_first(s);
}

/// The first message the list shows, open.
fn scene_open_first(s: &mut App) {
    if let Some(first) = message_list::rows(s).first().copied() {
        s.open_message(first);
    }
}

/// The message the list shows about `subject`, open.
fn scene_open_titled(s: &mut App, subject: &str) {
    let titled = |id: &&MessageId| s.store.message(**id).is_some_and(|message| message.subject == subject);
    if let Some(&message) = message_list::rows(s).iter().find(titled) {
        s.open_message(message);
    }
}

/// How much of the demo server's mail an earlier run read, for a scene.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Here {
    /// The newest, as a first pass reads it.
    Newest,
    /// All of it, the older mail read back to the first.
    All,
}

/// A personal Outlook account, holding no mail yet.
fn scene_outlook_account(s: &mut App) -> Option<Account> {
    let outlook = Account::new(AccountId(7), Provider::Microsoft(Directory::Personal), "nok@outlook.com", "Nok")
        .with_organization(Organization::Folders);
    if let Err(err) = s.store.add_account(outlook.clone(), Vec::new()) {
        s.report(err);
        return None;
    }
    Some(outlook)
}

/// The demo account as an earlier run left it, its mailboxes and as much of its mail as `here`
/// listed and nothing downloaded, kept in step with its server from now on; a server that answers
/// each call with `failure` from now on, when there is one. The fixture's accounts are closed in
/// the sidebar, for the demo account's to show. Its server.
fn scene_demo_account(s: &mut App, failure: Option<ServerError>, here: Here) -> DemoServer {
    let server = demo::server(&demo::account());
    scene_demo_account_on(s, &server, failure, here);
    server
}

/// The demo account as [`scene_demo_account`] has it, its mail on `server`.
fn scene_demo_account_on(s: &mut App, server: &DemoServer, failure: Option<ServerError>, here: Here) {
    s.add_demo_account();
    s.arrangement = Arrangement::restore(&[], [fixture::PERSONAL, fixture::WORK]);
    let now = format::now();
    let mut syncing = Syncing::new(demo::ACCOUNT, now);
    let mut session = server.session();
    let mut job = syncing.wake(&mut s.store, now);
    loop {
        while let Some(next) = job {
            job = syncing.finished(&mut s.store, ore_sync::run(&mut session, next), now).job;
        }
        let older = s.store.older_mail(Scope::AllMail).into_iter().next();
        match (here, older) {
            (Here::All, Some(behind)) => job = syncing.load_older(&mut s.store, behind.scope, now),
            (Here::All, None) | (Here::Newest, _) => break,
        }
    }
    server.fail_with(failure);
    s.syncs = Syncs::new(Box::new(Providers::default().serving(demo::ACCOUNT, server)), s.wake.clone());
}

/// The demo account as its first pass left it, searched for "lease" there and on its server,
/// which answers each call with `failure` when there is one.
fn scene_server_search(s: &mut App, failure: Option<ServerError>) {
    scene_demo_account(s, failure, Here::Newest);
    s.syncs.follow(&s.store, format::now());
    message_list::search_for(s, "lease");
}

/// Opens the demo account's mailbox with `role`, and its message about `subject`.
fn scene_demo_reading(s: &mut App, role: MailboxRole, subject: &str) {
    scene_demo_mailbox(s, role);
    scene_open_titled(s, subject);
}

/// Opens the demo account's mailbox with `role`.
fn scene_demo_mailbox(s: &mut App, role: MailboxRole) {
    if let Some(mailbox) = s.store.mailbox_with_role(demo::ACCOUNT, role).map(|mailbox| mailbox.id) {
        s.open_scope(Scope::Mailbox(mailbox));
    }
}

/// Settings open on the work account, for a scene.
fn scene_account(s: &mut App) {
    s.settings.open();
    if let Some(work) = s.store.account(fixture::WORK) {
        s.settings.open_account(work);
    }
}
