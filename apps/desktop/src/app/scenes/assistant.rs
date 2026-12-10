//! The assistant's scenes: Settings setting it up, a conversation summed up, a message written
//! with it, the chat beside the mail and what it reads. Their provider is the demo's own, in memory, answering as
//! Claude does: a snapshot reaches no provider.

use std::sync::Arc;

use ore_ai::{Change, Provider, Setup, Starter};
use ore_core::{Secret, fixture};
use ore_feature_assistant as chat;
use ore_keychain::{MemoryKeychain, Vault};
use ore_net::{FetchError, Http, Method, Request, Response};

use super::super::App;
use super::super::assistant::Assistant;

/// What the demo provider makes of any conversation: the demo's design one summed up, in its
/// language, as Claude answers.
const SUMMARY: &str = r#"{"stop_reason":"end_turn","content":[{"type":"text","text":"พลอยส่งร่างหน้า Reader รอบสอง และเพิ่ม state ตอนว่างกับตอนโหลดตามที่ขอแล้ว\n\n- ระยะหัวข้อกับเนื้อหาอยู่บน grid 8 pt และปุ่ม Archive ย้ายขึ้นไปบน toolbar\n- Empty บอกจำนวนข้อความในกล่อง ส่วน Loading แสดง preview จนเนื้อหาพร้อม\n- หน้า Reader เสร็จแล้ว หน้า Composer จะเริ่มพรุ่งนี้ 12 ธ.ค.\n\nสิ่งที่ต้องทำ:\n- ตอบพลอยว่าโอเคไหม ก่อนเริ่มหน้า Composer"}]}"#;

/// What the demo provider answers in the chat beside the mail: a reply to the demo's design
/// conversation, drafted, with the message it goes by cited.
const DRAFT: &str = r#"{"stop_reason":"end_turn","content":[{"type":"text","text":"พลอยเพิ่ม state ตอนว่างกับตอนโหลดตามที่ขอแล้ว และรอคำตอบว่าโอเคไหมก่อนเริ่มหน้า Composer พรุ่งนี้ [2] ร่างคำตอบไว้ให้แล้ว:\n\n<email>\nพลอยครับ\n\nstate ตอนว่างกับตอนโหลดโอเคแล้วครับ เริ่มหน้า Composer พรุ่งนี้ได้เลย\n\nขอบคุณครับ\n</email>"}]}"#;

/// The models the demo provider offers, newest first.
const MODELS: &str = r#"{"data":[
    {"id":"claude-fable-5-2"},{"id":"claude-opus-5-5"},{"id":"claude-sonnet-5-5"},{"id":"claude-haiku-5-5"}
]}"#;

/// The demo's provider, in memory: it lists its models, sums up any conversation as it does the
/// design one, and answers any question of the chat's with a reply to that one.
struct DemoProvider;

impl Http for DemoProvider {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        // Listing the models is the one thing asked with GET; the chat alone reads its mail
        // numbered, as `<mail>`.
        let body = match request.method {
            Method::Get => MODELS,
            _ if String::from_utf8_lossy(&request.body).contains("<mail>") => DRAFT,
            _ => SUMMARY,
        };
        Ok(Response { status: 200, content_type: Some("application/json".to_owned()), body: body.as_bytes().to_vec() })
    }
}

/// The assistant set up as `changes` say, on the demo provider, a key kept for each provider that
/// needs one.
fn set_up(s: &mut App, changes: &[Change]) {
    let mut setup = Setup::default();
    let vault = MemoryKeychain::new();
    for provider in Provider::ALL.into_iter().filter(|provider| provider.needs_key()) {
        if vault.keep(provider.name(), &Secret::new("demo-key")).is_ok() {
            setup.apply(Change::Key(provider, true));
        }
    }
    for change in changes {
        setup.apply(change.clone());
    }
    s.assistant = Assistant::new(setup, Arc::new(DemoProvider), Arc::new(vault), s.wake.clone());
    s.settings.ai_mut().load(s.assistant.setup());
}

/// Claude chosen, its model `claude-sonnet-5-5`.
pub(super) fn claude(s: &mut App) {
    set_up(
        s,
        &[Change::Provider(Some(Provider::Claude)), Change::Model(Provider::Claude, "claude-sonnet-5-5".to_owned())],
    );
}

/// A server on this computer that speaks OpenAI's API chosen, with a model of its own and no key.
pub(super) fn compatible(s: &mut App) {
    set_up(
        s,
        &[
            Change::Provider(Some(Provider::Compatible)),
            Change::Endpoint("http://localhost:11434/v1".to_owned()),
            Change::Model(Provider::Compatible, "llama3.3".to_owned()),
        ],
    );
}

/// The assistant's chat beside the design conversation, nothing asked in it yet.
pub(super) fn beside(s: &mut App) {
    claude(s);
    super::scene_reading(s, fixture::WORK_INBOX);
    chat::open(s);
}

/// …reading the newest of the personal inbox too, added from its menu, with a mention finding
/// more mail to add.
pub(super) fn adding(s: &mut App) {
    beside(s);
    let other = s.store.messages_in(ore_core::Scope::Mailbox(fixture::PERSONAL_INBOX))[0];
    chat::add(s, &[other]);
    chat::mention(s, "build");
}

/// …and asked to draft a reply: the answer cites the message it goes by, the reply a draft to use.
pub(super) fn drafted(s: &mut App) {
    beside(s);
    chat::start(s, Starter::Reply);
}
