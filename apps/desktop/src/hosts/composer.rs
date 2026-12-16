//! The composers, over the app's state: where their drafts are kept, what their messages start
//! from, and the panes they are written in.

use std::path::PathBuf;

use ore_ai::AskId;
use ore_core::document::SourceId;
use ore_core::{Address, Document, Draft, DraftId, MailStore, MessageId, Timestamp};
use ore_feature_composer::{ComposerHost, ComposerId, Dock, FileBatch};
use ore_feature_reader::Picture;
use ore_feature_workspace::Shows;

use crate::App;
use crate::app::Purpose;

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

    fn show_composer(&mut self, composer: ComposerId) {
        let shows = Shows::Draft(composer.number());
        // One already open comes forward in its own tab.
        if let Some(tab) = self.workspace.tab_showing(shows) {
            self.show_tab(tab);
        }
        self.workspace.open(shows);
    }

    fn composer_closed(&mut self, composer: ComposerId) {
        self.workspace.close(Shows::Draft(composer.number()));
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
