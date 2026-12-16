//! The assistant's scenes: Settings setting it up, a conversation summed up or translated, a
//! message written with it, the chat beside the mail and what it reads. Their provider is the
//! demo's own, in memory, answering as Claude does: a snapshot reaches no provider.

use std::sync::Arc;

use ore_ai::{Change, Provider, Setup, Starter};
use ore_core::{Secret, fixture};
use ore_feature_assistant as chat;
use ore_feature_reader as reader;
use ore_feature_settings as settings;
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

/// What the demo provider makes of the design conversation's messages in English: the one that
/// opened it, and Ploy's answer with the states she added.
const OPENING_TRANSLATED: &str = r#"{"stop_reason":"end_turn","content":[{"type":"text","text":"Hello,\n\nAttached is round two of the Reader page draft. This round the spacing between headings and body is all on the 8 pt grid, and the Archive button has moved up to the toolbar, as we discussed.\n\nPloy"}]}"#;
const ANSWER_TRANSLATED: &str = r#"{"stop_reason":"end_turn","content":[{"type":"text","text":"I've added the empty and loading states. If they look fine, I'll start on the Composer page tomorrow.\n\n• Empty: no message chosen yet, says how many messages the mailbox holds\n• Loading: shows the preview until the body is ready\n\nPage\tStatus\tDue\nReader\tDone\tToday\nComposer\tStarts tomorrow\t12 Dec\n\nAll the files are on the Reader round two page.\n\nPloy"}]}"#;

/// How the demo provider says the work account writes, from the mail it sent.
const STYLE: &str = r#"{"stop_reason":"end_turn","content":[{"type":"text","text":"- Opens with \"Hi\" and the first name in English, with no greeting in Thai\n- Gets to the point in the first sentence; two or three short sentences a message\n- Asks for one thing at a time, politely: \"Could you…\", \"ขอให้ลอง…นะครับ\"\n- Thai mail ends its sentences with ครับ and stays warm, never stiff\n- Signs off \"Thanks,\" then \"Nok\" on its own line\n- No exclamation marks, no emoji"}]}"#;

/// What it makes of one message alone: Ploy's answer, the newest of that conversation.
const MESSAGE_SUMMARY: &str = r#"{"stop_reason":"end_turn","content":[{"type":"text","text":"พลอยเพิ่ม state ตอนว่างกับตอนโหลดแล้ว และจะเริ่มหน้า Composer พรุ่งนี้ถ้าไม่มีอะไรแก้\n\n- Empty บอกจำนวนข้อความในกล่อง ส่วน Loading แสดง preview จนเนื้อหาพร้อม\n- หน้า Reader เสร็จวันนี้ หน้า Composer กำหนด 12 ธ.ค.\n\nสิ่งที่ต้องทำ:\n- ตอบพลอยว่าโอเคไหม"}]}"#;

/// The models the demo provider offers, newest first.
const MODELS: &str = r#"{"data":[
    {"id":"claude-fable-5-2"},{"id":"claude-opus-5-5"},{"id":"claude-sonnet-5-5"},{"id":"claude-haiku-5-5"}
]}"#;

/// The demo's provider, in memory: it lists its models, sums up any conversation as it does the
/// design one, translates any text as it does that one's messages, answers any question of the
/// chat's with a reply to it, and describes any mail sent as the work account's style.
struct DemoProvider;

impl Http for DemoProvider {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        // Listing the models is the one thing asked with GET. Every other request names each tag
        // in its ground rules, so what it works on is told by the tag that opens a line of its
        // own: the chat's mail numbered as `<mail>`, a translation's `<text>`, the `<emails>` a
        // style is learned from. Of Ploy's two messages, only her answer speaks of the Composer.
        let asked = String::from_utf8_lossy(&request.body);
        let works_on = |tag: &str| asked.contains(&format!("<{tag}>\\n"));
        if request.method != Method::Get && works_on("mail") && asked.contains("suggest what to do with each") {
            return Ok(answered(suggestions(&asked).into_bytes()));
        }
        let body = match request.method {
            Method::Get => MODELS,
            _ if works_on("mail") => DRAFT,
            _ if works_on("emails") => STYLE,
            _ if works_on("text") && asked.contains("Composer") => ANSWER_TRANSLATED,
            _ if works_on("text") => OPENING_TRANSLATED,
            // A transcript names each message's sender on a line of its own: one, one message.
            _ if asked.matches("** · ").count() == 1 => MESSAGE_SUMMARY,
            _ => SUMMARY,
        };
        Ok(answered(body.as_bytes().to_vec()))
    }
}

fn answered(body: Vec<u8>) -> Response {
    Response { status: 200, content_type: Some("application/json".to_owned()), body }
}

/// What the demo provider suggests doing with the demo's inboxes, by what each message is about.
const SUGGESTED: [(&str, &str); 7] = [
    ("Reader รอบสอง", "reply: พลอยรอคำตอบเรื่อง state ก่อนเริ่มหน้า Composer"),
    ("Nightly build", "archive: Every platform passed, nothing to do"),
    ("This week in Rust", "read: A newsletter, its news is in the subject"),
    ("Lunch on Friday", "reply: Anan asks whether you are free on Friday"),
    ("ใบแจ้งค่าบริการ", "week: ครบกำหนดชำระสัปดาห์หน้า"),
    ("Notes from the sync", "flag: Decisions for the release, worth finding again"),
    ("Invitation: Design", "archive: The review is over"),
];

/// The answer to `asked`, a line to each message of it [`SUGGESTED`] knows, by the number it was
/// given.
fn suggestions(asked: &str) -> String {
    let numbered = asked.split("\\n[").filter_map(|entry| entry.split_once("] From: "));
    let lines: Vec<String> = numbered
        .filter_map(|(number, entry)| {
            let (_, says) = SUGGESTED.iter().find(|(about, _)| entry.contains(about))?;
            Some(format!("[{number}] {says}"))
        })
        .collect();
    let text = lines.join("\\n");
    format!(r#"{{"stop_reason":"end_turn","content":[{{"type":"text","text":"{text}"}}]}}"#)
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
fn compatible(s: &mut App) {
    set_up(
        s,
        &[
            Change::Provider(Some(Provider::Compatible)),
            Change::Endpoint("http://localhost:11434/v1".to_owned()),
            Change::Model(Provider::Compatible, "llama3.3".to_owned()),
        ],
    );
}

/// Settings on AI, Claude chosen, its key kept and its models listed.
pub(super) fn settings_claude(s: &mut App) {
    claude(s);
    s.set_up_assistant();
}

/// Settings on AI, a server on this computer chosen, asked without a key.
pub(super) fn settings_compatible(s: &mut App) {
    compatible(s);
    s.set_up_assistant();
}

/// A new message, its writing assistant open with the keyboard in it.
pub(super) fn writing(s: &mut App) {
    claude(s);
    super::scene_reading(s, fixture::PERSONAL_INBOX);
    s.new_message();
    ore_feature_composer::assist(s);
}

/// The design conversation summed up, in a card above it.
pub(super) fn summed(s: &mut App) {
    claude(s);
    super::scene_reading(s, fixture::WORK_INBOX);
    reader::summarize(s);
}

/// …its newest message summed up alone, in a card above what it says.
pub(super) fn message_summed(s: &mut App) {
    claude(s);
    super::scene_reading(s, fixture::WORK_INBOX);
    if let Some(open) = s.selection.open() {
        reader::summarize_message(s, open);
    }
}

/// Settings on AI, how the person writes from the work account learned from the mail it sent,
/// its guide open to read and change.
pub(super) fn styled(s: &mut App) {
    claude(s);
    s.set_up_assistant();
    settings::learn_style(s, fixture::WORK);
}

/// The design conversation read in English: Ploy's messages translated where they stand, the
/// person's own left as written.
pub(super) fn translated(s: &mut App) {
    claude(s);
    super::scene_reading(s, fixture::WORK_INBOX);
    reader::translate_conversation(s);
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

/// …reading a file that came with the conversation too, the newest of them, with a mention
/// offering the conversation's people and the files it doesn't read yet.
pub(super) fn files(s: &mut App) {
    beside(s);
    let conversation = s.selection.open().map(|open| s.store.conversation(open)).unwrap_or_default();
    if let Some(file) = ore_ai::files::offered(&s.store, conversation).pop() {
        chat::add_file(s, file.message, &file.part);
    }
    chat::mention(s, "");
}

/// …and the next message down carried out of the list and held over the panel, which says it
/// takes it: the card under the pointer that says what is carried is the pointer's own, so a
/// snapshot has none.
pub(super) fn taking(s: &mut App) {
    drafted(s);
    let other = ore_feature_message_list::rows(s)[1];
    ore_feature_message_list::carry(s, other);
    chat::hold_mail_over(s);
}

/// The chats kept, listed from the panel's header: one about the newest of the personal inbox,
/// and the one that shows, gone on from the design conversation's summary.
pub(super) fn history(s: &mut App) {
    claude(s);
    super::scene_reading(s, fixture::PERSONAL_INBOX);
    chat::follow_up(s, "What is new this week?", "Incremental builds got faster [1].");
    super::scene_reading(s, fixture::WORK_INBOX);
    chat::follow_up(
        s,
        "Summarize this for me.",
        "- Round two of the design is up [3].\n- Mika asks for comments by Thursday [2].",
    );
    chat::show_history(s);
}

/// …and asked to draft a reply: the answer cites the message it goes by, the reply a draft to use.
pub(super) fn drafted(s: &mut App) {
    beside(s);
    chat::start(s, Starter::Reply);
}
