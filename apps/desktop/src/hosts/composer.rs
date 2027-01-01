//! The composers, over the app's state: where their drafts are kept, and what their messages start
//! from.

use std::path::PathBuf;

use ore_ai::AskId;
use ore_core::copied::CopiedPicture;
use ore_core::document::SourceId;
use ore_core::{Address, Document, Draft, DraftId, MailStore, MessageId, OutgoingAttachment, Timestamp};
use ore_feature_composer::{ComposerHost, ComposerId, Dock, FileBatch, Reads};
use ore_feature_reader::{Picture, Reading};
use ore_mime::document::copied_pictures;
use ore_ui::keys::Keyboard;
use rune::Tx;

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

    fn keyboard(&self) -> Keyboard<'_> {
        App::keyboard(self)
    }

    fn new_draft_id(&mut self) -> DraftId {
        App::new_draft_id(self)
    }

    fn read_message(&mut self, composer: ComposerId, message: MessageId, reads: Reads) {
        self.read_original(composer, message, reads);
    }

    fn read_files(&mut self, batch: FileBatch, paths: Vec<PathBuf>) {
        App::read_files(self, batch, paths);
    }

    fn copied_pictures(&self, html: &str) -> Vec<CopiedPicture> {
        copied_pictures(html)
    }

    fn fetch_pictures(&mut self, batch: FileBatch, addresses: Vec<String>) {
        App::fetch_pictures(self, batch, addresses);
    }

    fn open_file(&mut self, file: OutgoingAttachment, tx: &mut Tx) {
        self.open_attached(file, tx);
    }

    fn save_draft(&mut self, draft: Draft, filed: Option<MessageId>) -> Option<MessageId> {
        App::save_draft(self, draft, filed)
    }

    fn finish_draft(&mut self, id: &DraftId) {
        App::finish_draft(self, id);
    }

    fn discard_draft(&mut self, id: &DraftId, filed: Option<MessageId>) {
        App::discard_draft(self, id, filed);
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

    fn loads_enclosed_from_web(&self, composer: ComposerId) -> bool {
        self.loads_enclosed_from_web(composer)
    }

    fn picture(&self, composer: ComposerId, content_id: &str) -> Picture<'_> {
        self.bodies.drafted_picture(composer, content_id)
    }

    fn answers_here(&self, message: MessageId) -> bool {
        self.reads_conversation_of(message)
    }

    fn awaits_text_of(&self, message: MessageId) -> bool {
        matches!(self.bodies.reading(message), Reading::Pending)
    }
}
