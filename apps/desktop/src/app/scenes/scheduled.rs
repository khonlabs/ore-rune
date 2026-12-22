//! An answer the person scheduled on Gmail's own page, waiting there to be sent.

use ore_core::chat::ConversationView;
use ore_core::later::SendLater;
use ore_core::{Body, fixture};
use ore_feature_settings::Choice;
use ore_ui::format;

use super::scene_reading;
use crate::app::App;

/// The answer open, in the conversation of the work inbox's first message.
pub(super) fn reading(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    let Some(answered) = s.selection.open().and_then(|open| s.store.message(open)) else { return };
    let tomorrow = SendLater::TomorrowMorning.at(format::now(), &format::zone());
    let answer = fixture::scheduled(answered, tomorrow);
    let body = Body::text(answer.preview.clone());
    match s.store.ingest(answer).and_then(|id| s.store.set_body(id, body).map(|()| id)) {
        Ok(id) => s.open_message(id),
        Err(err) => panic!("the scheduled answer doesn’t fit the demo: {err}"),
    }
}

/// …and as a chat.
pub(super) fn reading_as_chat(s: &mut App) {
    s.make_choice(Choice::ConversationView(ConversationView::Chat));
    reading(s);
}
