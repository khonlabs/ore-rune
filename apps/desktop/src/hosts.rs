//! Each feature's host trait, implemented over [`App`]. This is the only place a feature's needs
//! meet the app's state.

use std::path::PathBuf;

use ore_ai::AskId;
use ore_calendar::busy::BusyQuery;
use ore_calendar::event::{EventId, Response};
use ore_calendar::sync::Searched;
use ore_calendar::{CalendarId, CalendarIntent, CalendarStore};
use ore_core::adding::{Offer, Service};
use ore_core::chat::{ChatOrder, ConversationView};
use ore_core::document::{Href, RemoteContent, SourceId};
use ore_core::selection::Event;
use ore_core::server_search;
use ore_core::sync::Status;
use ore_core::{
    Account, AccountEdit, AccountId, Action, Address, Answer, Carried, Category, Document, Draft, DraftId, Filter,
    MailIntent, MailStore, MailboxId, MessageId, OutboxId, Prefill, Scope, SearchQuery, Selection, ServerError, Tabs,
    Timestamp, Unsubscribe,
};
use ore_feature_accounts::{self as accounts, AccountsHost, Attempt, Sheet};
use ore_feature_assistant::{Asked, AssistantHost, Drafted, Panel};
use ore_feature_calendar::{self as calendar, CalendarChoice, CalendarChoices, CalendarHalf, CalendarHost, Kind};
use ore_feature_composer::{self as composer, ComposerHost, ComposerId, Dock, FileBatch, Request};
use ore_feature_message_list::{
    self as message_list, BodySearch, ExcerptRequest, MessageList, MessageListHost, OlderMail, RowAct,
};
use ore_feature_outbox::{Outbox, OutboxHost};
use ore_feature_overview::{Overview, OverviewHost};
use ore_feature_reader::{self as reader, Invited, Picture, Reader, ReaderHost, Reading};
use ore_feature_settings::{Choice, Choices, MailApp, NotificationAccess, Removal, Settings, SettingsHost, Updates};
use ore_feature_sidebar::{Arrangement, SidebarHost};
use ore_ui::keys::ShortcutGroup;
use ore_ui::prose::TextScale;
use rune::{El, Image, PointerPress, Tx};
use rune_kit::Kit;

use crate::app::Purpose;
use crate::{App, app, shell};

impl AccountsHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn sheet(&self) -> &Sheet {
        &self.account_sheet
    }

    fn sheet_mut(&mut self) -> &mut Sheet {
        &mut self.account_sheet
    }

    fn signs_in_on(&self, service: Service) -> bool {
        App::signs_in_on(self, service)
    }

    fn sign_in(&mut self, attempt: Attempt) {
        App::sign_in(self, attempt);
    }

    fn stop_signing_in(&mut self) {
        App::stop_signing_in(self);
    }
}

impl CalendarHost for App {
    fn calendars(&self) -> &CalendarStore {
        &self.calendars
    }

    fn calendar_half(&self) -> &CalendarHalf {
        &self.calendar.half
    }

    fn calendar_half_mut(&mut self) -> &mut CalendarHalf {
        &mut self.calendar.half
    }

    fn calendar_choices(&self) -> &CalendarChoices {
        &self.calendar.choices
    }

    fn make_calendar_choice(&mut self, choice: CalendarChoice) {
        App::make_calendar_choice(self, choice);
    }

    fn keep_view(&mut self, kind: Kind) {
        self.keep_calendar_view(kind);
    }

    fn accounts(&self) -> &[Account] {
        self.store.accounts()
    }

    fn calendar_status(&self, account: AccountId) -> Option<Status> {
        App::calendar_status(self, account)
    }

    fn unread_calendar(&self, id: CalendarId) -> Option<ServerError> {
        App::unread_calendar(self, id)
    }

    fn change_calendars(&mut self, intent: CalendarIntent) -> bool {
        App::change_calendars(self, intent)
    }

    fn random(&self) -> u128 {
        app::random_number()
    }

    fn people_matching(&self, typed: &str, limit: usize) -> Vec<Address> {
        App::people_matching(self, typed, limit)
    }

    fn sign_in_again(&mut self, account: AccountId) {
        accounts::renew(self, account);
    }

    fn can_refresh_services(&self) -> bool {
        self.can_refresh_all_calendars()
    }

    fn refresh_services(&mut self) -> bool {
        self.refresh_all_calendars()
    }

    fn search_services(&mut self, words: &[String]) {
        self.search_calendar_services(words);
    }

    fn services_searched(&self, words: &[String]) -> Vec<(AccountId, Option<Searched>)> {
        self.calendar_services_searched(words)
    }

    fn open_link(&mut self, href: &Href, tx: &mut Tx) {
        App::open_link(self, href, tx);
    }

    fn write(&mut self, prefill: Prefill) {
        App::write(self, prefill);
    }

    fn add_calendar(&mut self, account: AccountId, remote: String) {
        App::add_calendar(self, account, remote);
    }

    fn find_busy(&mut self, account: AccountId, query: BusyQuery) {
        App::find_busy(self, account, query);
    }
}

impl SidebarHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn selected_scope(&self) -> Scope {
        self.scope
    }

    fn select_scope(&mut self, scope: Scope, _: &mut Tx) {
        self.open_scope(scope);
    }

    fn arrangement(&self) -> &Arrangement {
        &self.arrangement
    }

    fn arrangement_mut(&mut self) -> &mut Arrangement {
        &mut self.arrangement
    }

    fn keep_arrangement(&mut self) {
        App::keep_arrangement(self);
    }

    fn sync_status(&self, account: AccountId) -> Option<Status> {
        self.account_status(account)
    }

    fn update_password(&mut self, account: AccountId) {
        accounts::renew(self, account);
    }

    fn conversations(&self) -> bool {
        self.choices.group_conversations
    }

    fn takes(&self, carried: &Carried, mailbox: MailboxId) -> bool {
        self.filing(carried, mailbox).is_some()
    }

    fn file(&mut self, carried: &Carried, mailbox: MailboxId) {
        if let Some(intent) = self.filing(carried, mailbox) {
            self.perform(intent);
        }
    }
}

impl SettingsHost for App {
    fn settings(&self) -> &Settings {
        &self.settings
    }

    fn settings_mut(&mut self) -> &mut Settings {
        &mut self.settings
    }

    fn choices(&self) -> &Choices {
        &self.choices
    }

    fn make_choice(&mut self, choice: Choice) {
        App::make_choice(self, choice);
    }

    fn shortcuts(&self) -> Vec<ShortcutGroup> {
        shell::shortcuts()
    }

    fn store(&self) -> &MailStore {
        &self.store
    }

    fn edit_account(&mut self, id: AccountId, edit: AccountEdit) {
        App::edit_account(self, id, edit);
    }

    fn filter_existing(&mut self, id: AccountId, filter: &Filter) {
        App::filter_existing(self, id, filter);
    }

    fn move_account(&mut self, id: AccountId, position: usize) {
        App::move_account(self, id, position);
    }

    fn remove_account(&mut self, id: AccountId, removal: Removal, tx: &mut Tx) {
        App::remove_account(self, id, removal, tx.clock());
    }

    fn open_link(&mut self, href: &Href, tx: &mut Tx) {
        App::open_link(self, href, tx);
    }

    fn add_account(&mut self) {
        accounts::add(self, Offer::default());
    }

    fn update_password(&mut self, id: AccountId) {
        accounts::renew(self, id);
    }

    fn mail_app(&self) -> Option<&MailApp> {
        self.mail_app.as_ref().map(|mail_app| mail_app.record())
    }

    fn make_default_mail_app(&mut self) {
        App::make_default_mail_app(self);
    }

    fn updates(&self) -> Option<&Updates> {
        self.updating.as_ref().map(|updating| updating.record())
    }

    fn check_for_updates(&mut self) {
        App::check_for_updates(self);
    }

    fn restart_to_update(&mut self) {
        App::restart_to_update(self);
    }

    fn notification_access(&self) -> Option<NotificationAccess> {
        self.notifications.access()
    }

    fn open_notification_settings(&mut self, tx: &mut Tx) {
        App::open_notification_settings(self, tx);
    }

    fn calendar_settings(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        calendar::settings_page(self, k, layer)
    }

    fn ai_setup(&self) -> &ore_ai::Setup {
        self.assistant.setup()
    }

    fn change_ai(&mut self, change: ore_ai::Change) -> bool {
        App::change_ai(self, change)
    }

    fn keep_key(&mut self, provider: ore_ai::Provider, key: ore_core::Secret) -> AskId {
        self.assistant.keep(provider, key)
    }

    fn forget_key(&mut self, provider: ore_ai::Provider) -> AskId {
        self.assistant.forget(provider)
    }

    fn learn_style(&mut self, id: AccountId) -> AskId {
        App::learn_style(self, id)
    }

    fn stop_learning(&mut self, ask: AskId) {
        self.assistant.stop(ask);
    }
}

impl MessageListHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn scope(&self) -> Scope {
        self.scope
    }

    fn selection(&self) -> &Selection {
        &self.selection
    }

    fn choose(&mut self, event: Event) {
        App::choose(self, event);
    }

    fn open_menu(&mut self, row: MessageId, at: PointerPress) {
        reader::open_menu(self, row, at);
    }

    fn open_snooze_menu(&mut self, row: MessageId, at: PointerPress) {
        reader::open_snooze_menu(self, row, at);
    }

    fn conversations(&self) -> bool {
        self.choices.group_conversations
    }

    fn act(&mut self, row: MessageId, act: RowAct, tx: &mut Tx) {
        let messages = message_list::stood_for(self, [row]);
        let (command, messages) = match act {
            RowAct::Archive => (reader::Command::Archive, messages),
            RowAct::Trash => (reader::Command::Trash, messages),
            RowAct::MoveToInbox => (reader::Command::MoveToInbox, messages),
            RowAct::MarkRead(read) => (reader::Command::MarkRead(read), messages),
            // A conversation's flag, as Gmail's star: on, it flags the newest message; off, it
            // takes every flag in it off.
            RowAct::ToggleFlag => {
                let flagged: Vec<MessageId> =
                    messages.into_iter().filter(|id| self.store.message(*id).is_some_and(|m| m.is_flagged())).collect();
                (reader::Command::ToggleFlag, if flagged.is_empty() { vec![row] } else { flagged })
            }
            // A conversation is important while any message of it is, as Gmail marks it whole.
            RowAct::ToggleImportant => {
                let whole = message_list::marked_together(self, [row]);
                let store = &self.store;
                let important =
                    whole.iter().any(|id| store.message(*id).and_then(|m| store.importance(m)) == Some(true));
                (reader::Command::MarkImportant(!important), whole)
            }
        };
        reader::run_on(self, command, &messages, tx);
    }

    fn menu_messages(&self) -> &[MessageId] {
        self.reader.menu_messages()
    }

    fn edit_draft(&mut self, message: MessageId) {
        composer::open(self, Request::Edit(message));
    }

    fn message_list(&self) -> &MessageList {
        &self.message_list
    }

    fn message_list_mut(&mut self) -> &mut MessageList {
        &mut self.message_list
    }

    fn find_in_bodies(&mut self, search: BodySearch) {
        App::find_in_bodies(self, search);
    }

    fn cut_excerpts(&mut self, request: ExcerptRequest) {
        App::cut_excerpts(self, request);
    }

    fn older_mail(&self) -> OlderMail {
        App::older_mail(self)
    }

    fn load_older(&mut self, again: bool) {
        App::load_older(self, again);
    }

    fn can_search_servers(&self) -> bool {
        App::can_search_servers(self)
    }

    fn server_search(&self) -> Option<&server_search::Search> {
        App::server_search(self)
    }

    fn search_servers(&mut self, search: Option<(SearchQuery, Scope)>) {
        App::search_servers(self, search);
    }

    fn more_results(&mut self, again: bool) {
        App::more_results(self, again);
    }

    fn logo(&self, email: &str) -> Option<&Image> {
        App::logo(self, email)
    }

    fn tabs(&self) -> Tabs {
        self.choices.inbox_tabs
    }

    fn sort(&mut self, messages: &[MessageId], category: Category) {
        self.perform(MailIntent::new(Action::Sort(category), messages.iter().copied()));
    }
}

impl OverviewHost for App {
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
        App::choose(self, Event::Choose(message));
    }

    fn logo(&self, email: &str) -> Option<&Image> {
        App::logo(self, email)
    }
}

impl ReaderHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn scope(&self) -> Scope {
        self.scope
    }

    fn selection(&self) -> &Selection {
        &self.selection
    }

    fn remote_content(&self) -> RemoteContent {
        self.choices.remote_content
    }

    fn single_keys(&self) -> bool {
        self.choices.single_keys
    }

    fn conversations(&self) -> bool {
        self.choices.group_conversations
    }

    fn tabs(&self) -> Tabs {
        self.choices.inbox_tabs
    }

    fn stood_for(&self, chosen: &[MessageId]) -> Vec<MessageId> {
        message_list::stood_for(self, chosen.iter().copied())
    }

    fn marked_together(&self, chosen: &[MessageId]) -> Vec<MessageId> {
        message_list::marked_together(self, chosen.iter().copied())
    }

    fn text_scale(&self) -> TextScale {
        self.text_scale
    }

    fn conversation_view(&self) -> ConversationView {
        self.choices.conversation_view
    }

    fn chat_order(&self) -> ChatOrder {
        self.choices.chat_order
    }

    fn choose_conversation_view(&mut self, view: ConversationView) {
        self.make_choice(Choice::ConversationView(view));
    }

    fn apply(&mut self, intent: MailIntent, _: &mut Tx) {
        self.perform(intent);
    }

    fn reader(&self) -> &Reader {
        &self.reader
    }

    fn reader_mut(&mut self) -> &mut Reader {
        &mut self.reader
    }

    fn reading(&self, message: MessageId) -> Reading<'_> {
        self.bodies.reading(message)
    }

    fn picture(&self, message: MessageId, source: SourceId) -> Picture<'_> {
        self.bodies.picture(message, source)
    }

    fn open_link(&mut self, href: &Href, tx: &mut Tx) {
        App::open_link(self, href, tx);
    }

    fn open_file(&mut self, message: MessageId, part: &str, tx: &mut Tx) {
        App::open_file(self, message, part, tx);
    }

    fn unsubscribe(&self, message: MessageId) -> Option<&Unsubscribe> {
        self.bodies.unsubscribe(message)
    }

    fn unsubscribe_from(&mut self, message: MessageId, tx: &mut Tx) {
        App::unsubscribe_from(self, message, tx);
    }

    fn save_file(&mut self, message: MessageId, part: &str, tx: &mut Tx) {
        App::save_file(self, message, part, tx);
    }

    fn is_saving(&self, message: MessageId, part: &str) -> bool {
        App::is_saving(self, message, part)
    }

    fn print(&mut self, messages: Vec<MessageId>, tx: &mut Tx) {
        App::print(self, messages, tx);
    }

    fn download_message(&mut self, message: MessageId, tx: &mut Tx) {
        App::download_message(self, message, tx);
    }

    fn forward_as_attachment(&mut self, messages: Vec<MessageId>, tx: &mut Tx) {
        App::forward_as_attachment(self, messages, tx);
    }

    fn block_sender(&mut self, account: AccountId, email: &str, blocked: bool) {
        App::block_sender(self, account, email, blocked);
    }

    fn filter_like(&mut self, message: MessageId) {
        App::filter_like(self, message);
    }

    fn compose_answer(&mut self, message: MessageId, answer: Answer) {
        composer::open(self, Request::Answer(message, answer));
    }

    fn edit_draft(&mut self, message: MessageId) {
        composer::open(self, Request::Edit(message));
    }

    fn is_writing(&self) -> bool {
        !self.dock.is_empty()
    }

    fn download_again(&mut self, message: MessageId) {
        self.bodies.forget(message);
    }

    fn logo(&self, email: &str) -> Option<&Image> {
        App::logo(self, email)
    }

    fn invitation(&self, message: MessageId) -> Option<Invited<'_>> {
        self.invitations.invited(message)
    }

    fn answer_invitation(&mut self, target: EventId, response: Response) {
        self.change_calendars(CalendarIntent::Respond { target, response, comment: None });
    }

    fn assistant(&self) -> &ore_ai::Setup {
        self.assistant.setup()
    }

    fn summarize(&mut self, mail: String) -> AskId {
        let answer_in = self.assistant.setup().language;
        self.assistant.ask(Purpose::Summary, ore_ai::Task::Summarize { mail, answer_in })
    }

    fn reads_in(&self) -> ore_ai::Language {
        App::reads_in(self)
    }

    fn translate(&mut self, text: String, to: ore_ai::Language) -> AskId {
        self.assistant.ask(Purpose::Translation, ore_ai::Task::Translate { text, to })
    }

    fn follow_up(&mut self, summary: String) {
        let asked = ore_ai::Starter::Summarize.question(self.reads_in());
        ore_feature_assistant::follow_up(self, &asked, &summary);
    }

    fn add_file_to_assistant(&mut self, message: MessageId, part: &str) {
        ore_feature_assistant::add_file(self, message, part);
    }

    fn add_to_assistant(&mut self, messages: &[MessageId]) {
        ore_feature_assistant::add(self, messages);
    }

    fn set_up_assistant(&mut self) {
        App::set_up_assistant(self);
    }
}

impl AssistantHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn selection(&self) -> &Selection {
        &self.selection
    }

    fn panel(&self) -> &Panel {
        &self.assistant_panel
    }

    fn panel_mut(&mut self) -> &mut Panel {
        &mut self.assistant_panel
    }

    fn assistant(&self) -> &ore_ai::Setup {
        self.assistant.setup()
    }

    fn set_up_assistant(&mut self) {
        App::set_up_assistant(self);
    }

    fn reads_in(&self) -> ore_ai::Language {
        App::reads_in(self)
    }

    fn people_matching(&self, typed: &str, limit: usize) -> Vec<Address> {
        App::people_matching(self, typed, limit)
    }

    fn ask(&mut self, asked: Asked) -> AskId {
        self.assistant.ask_about(asked)
    }

    fn stop(&mut self, ask: AskId) {
        self.assistant.stop(ask);
    }

    fn show(&mut self, message: MessageId) {
        self.go_to(message);
    }

    fn can_insert(&self) -> bool {
        self.dock.takes_text()
    }

    fn write(&mut self, how: Drafted, text: String, now: f64) {
        self.write_drafted(how, text, now);
    }
}

impl ComposerHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn dock(&self) -> &Dock {
        &self.dock
    }

    fn dock_mut(&mut self) -> &mut Dock {
        &mut self.dock
    }

    fn new_draft_id(&mut self) -> DraftId {
        App::new_draft_id(self)
    }

    fn read_message(&mut self, composer: ComposerId, message: MessageId, files: bool) {
        self.read_original(composer, message, files);
    }

    fn read_files(&mut self, batch: FileBatch, paths: Vec<PathBuf>) {
        App::read_files(self, batch, paths);
    }

    fn save_draft(&mut self, draft: Draft, taken_from: Option<MessageId>) {
        App::save_draft(self, draft, taken_from);
    }

    fn discard_draft(&mut self, id: &DraftId, taken_from: Option<MessageId>) {
        App::discard_draft(self, id, taken_from);
    }

    fn send(&mut self, draft: Draft) {
        App::send(self, draft);
    }

    fn schedule(&mut self, draft: Draft, at: Timestamp) {
        App::schedule(self, draft, at);
    }

    fn assistant(&self) -> &ore_ai::Setup {
        self.assistant.setup()
    }

    fn assist(&mut self, task: ore_ai::Task) -> AskId {
        self.assistant.ask(Purpose::Writing, task)
    }

    fn set_up_assistant(&mut self) {
        App::set_up_assistant(self);
    }

    fn people_matching(&self, typed: &str, limit: usize) -> Vec<Address> {
        App::people_matching(self, typed, limit)
    }

    fn enclosed_page(&self, composer: ComposerId) -> Option<&Document> {
        self.bodies.enclosed_page(composer)
    }

    fn enclosed_picture(&self, composer: ComposerId, source: SourceId) -> Picture<'_> {
        self.bodies.enclosed_picture(composer, source)
    }

    fn picture(&self, composer: ComposerId, content_id: &str) -> Picture<'_> {
        self.bodies.drafted_picture(composer, content_id)
    }
}

impl OutboxHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn outbox(&self) -> &Outbox {
        &self.outbox
    }

    fn outbox_mut(&mut self) -> &mut Outbox {
        &mut self.outbox
    }

    fn send_now(&mut self, id: OutboxId) {
        App::send_now(self, id);
    }

    fn edit_unsent(&mut self, id: OutboxId) {
        App::edit_unsent(self, id);
    }

    fn discard_unsent(&mut self, id: OutboxId) {
        App::discard_unsent(self, id);
    }

    fn show_sent(&mut self, account: AccountId) {
        App::show_sent(self, account);
    }

    fn open_unsaved(&mut self, message: MessageId) {
        composer::open(self, Request::Edit(message));
    }

    fn discard_unsaved(&mut self, message: MessageId) {
        if let Some(id) = self.store.draft(message).map(|draft| draft.id.clone()) {
            composer::discard_draft(self, &id);
        }
    }
}
