//! Ore in a headless window for tests, driven as the person drives it: by element keys, clicks
//! and key presses.

use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use jiff::SignedDuration;
use ore_core::{
    Account, AccountId, Address, Attachments, Category, Flags, Header, MailStore, MailboxRole, MessageId, Provider,
    RemoteMailbox, RemoteMailboxId, RemoteRef, Scope,
};
use ore_feature_message_list as message_list;
use ore_store::Database;
use ore_sync::demo::DemoServer;
use ore_ui::format;
use rune::memo::MemoVerifyMode;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

use crate::app::App;
use crate::app::fake_web::FakeWeb;

/// Ore on the demo, its pictures on the web coming from nowhere.
pub(crate) fn demo() -> App {
    App::demo(Arc::new(FakeWeb::default()), None)
}

/// The mail the file at `path` holds now, an Ore that has it open or not: read from a copy, as that
/// Ore lets no other open it.
pub(crate) fn kept_at(path: &Path) -> MailStore {
    let folder = tempfile::tempdir().unwrap();
    let copy = folder.path().join("Mail.sqlite");
    std::fs::copy(path, &copy).unwrap();
    let log = path.with_extension("sqlite-wal");
    if log.exists() {
        std::fs::copy(log, copy.with_extension("sqlite-wal")).unwrap();
    }
    Database::open(&copy).unwrap().load().unwrap()
}

/// The account beside the demo's that [`served`] keeps in step with a server.
pub(crate) const SERVED: AccountId = AccountId(3);

/// A server holding an Inbox, empty until a test puts mail in it, which brings what changed on it
/// when Get Mail asks.
pub(crate) fn inbox_server() -> DemoServer {
    DemoServer::new(vec![RemoteMailbox::new(RemoteMailboxId::new("INBOX"), MailboxRole::Inbox, "INBOX")]).silent()
}

/// Ore on the demo, beside it the account [`SERVED`], kept in step with `server`.
pub(crate) fn served(server: &DemoServer) -> App {
    demo().served(Account::new(SERVED, Provider::Demo, "me@demo.example", "Me"), server)
}

/// A message `server` calls `remote`, in its Inbox, the newest there is: it came a minute ago.
pub(crate) fn arriving(remote: &str) -> Header {
    Header {
        reference: RemoteRef::new(remote),
        mailboxes: vec![RemoteMailboxId::new("INBOX")],
        from: Address::new("Ploy", "ploy@example.com"),
        to: vec![Address::new("Me", "me@demo.example")],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: Vec::new(),
        subject: format!("About {remote}"),
        preview: format!("What {remote} says"),
        received: format::now() - SignedDuration::from_mins(1),
        flags: Flags::empty(),
        message_id: Some(format!("<{remote}@example.com>")),
        original_message_id: None,
        in_reply_to: None,
        references: Vec::new(),
        thread_hint: None,
        size: None,
        attachments: Attachments::default(),
        draft_id: None,
        version: None,
        revised: false,
        list_id: None,
        category: Category::Primary,
    }
}

/// Ore on the demo as the scene `name` leaves it.
pub(crate) fn scene(name: &str) -> App {
    let mut app = demo();
    let (_, scene) = crate::app::SCENES.iter().find(|(scene, _)| *scene == name).expect("a scene Ore has");
    scene(&mut app);
    app
}

/// `app` in a window built as Ore's own is, so that what no input caused lands at once there too;
/// woken through the channel it returns.
pub(crate) fn window(app: App) -> (Runtime<App>, mpsc::Receiver<()>) {
    window_sized(app, crate::SIZE)
}

/// [`window`], `size` points wide and tall.
pub(crate) fn window_sized(app: App, size: (f32, f32)) -> (Runtime<App>, mpsc::Receiver<()>) {
    let env = Env { system_dark: false, scale: 2.0 };
    let mut rt = rune::App::new(crate::spec())
        .init(move || app)
        .on_quit_request_with_reason(App::may_quit)
        .headless_runtime(size, env);
    // What is kept as it was drawn shows what a new drawing of it would.
    rt.verify_memos(MemoVerifyMode::Strict { every: 1 });
    let (wake, woken) = mpsc::channel();
    // Once a test is over, nobody listens.
    rt.state.setup(Arc::new(move || wake.send(()).unwrap_or(())));
    rt.frame(0.0);
    (rt, woken)
}

/// The demo in a window, its pictures on the web coming from `web`.
pub(crate) fn demo_window(web: Arc<FakeWeb>) -> (Runtime<App>, mpsc::Receiver<()>) {
    window(App::demo(web, None))
}

/// Runs frames until everything the window asked for has come and is drawn.
pub(crate) fn settle(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>) {
    loop {
        rt.frame(1.0 / 60.0);
        if rt.state.is_settled() {
            rt.frame(1.0 / 60.0);
            return;
        }
        woken.recv_timeout(Duration::from_secs(10)).expect("finished work wakes the window");
    }
}

/// Presses the tab labelled `label`, a segment of a switch or of a panel's tabs, and lets what
/// that asked for come in.
pub(crate) fn press_tab(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, label: &str) {
    tap_tab(rt, label);
    settle(rt, woken);
}

/// Presses the tab labelled `label` and draws the first frame of what that changed.
pub(crate) fn tap_tab(rt: &mut Runtime<App>, label: &str) {
    tap(rt, "tab", label);
}

/// Presses the choice labelled `label`, a segment of a form's, and draws the first frame of what that
/// changed.
pub(crate) fn tap_choice(rt: &mut Runtime<App>, label: &str) {
    tap(rt, "radio", label);
}

/// Presses the `role` labelled `label` and draws the first frame of what that changed.
fn tap(rt: &mut Runtime<App>, role: &str, label: &str) {
    // What moves in, as a half of the window does, rests before the press.
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.role == role && e.label.as_deref() == Some(label));
    let [x, y, w, h] = found.unwrap_or_else(|| panic!("a {role} is labelled {label}")).rect;
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

/// Runs frames until `key` holds still, as it moves when the page glides to an answer: what a hand
/// presses has come to rest.
fn rest(rt: &mut Runtime<App>, key: &str) {
    let place = |rt: &Runtime<App>| {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect)
    };
    let mut was = place(rt);
    for _ in 0..180 {
        rt.frame(1.0 / 60.0);
        let now = place(rt);
        let still = match (was, now) {
            (Some(was), Some(now)) => was.iter().zip(now).all(|(was, now)| (was - now).abs() < 0.5),
            (was, now) => was.is_none() && now.is_none(),
        };
        if still {
            return;
        }
        was = now;
    }
}

/// Clicks `key` and lets what that asked for come in.
pub(crate) fn click(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, key: &str) {
    rest(rt, key);
    rt.click(key);
    settle(rt, woken);
}

/// Presses Tab until the keyboard is on `key`, which brings it into view.
pub(crate) fn tab_to(rt: &mut Runtime<App>, key: &str) {
    // More stops than any form of Ore's has.
    for _ in 0..64 {
        if rt.presented_focus_key() == Some(key) {
            return;
        }
        press(rt, Key::Tab, Mods::default());
    }
    panic!("Tab never reaches {key}");
}

/// Right-clicks the middle of `key`, as a secondary press, and lets what that asked for come in.
pub(crate) fn right_click(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, key: &str) {
    let element = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key));
    let [x, y, w, h] = element.unwrap_or_else(|| panic!("{key} is on screen")).rect;
    rt.secondary_down(x + w / 2.0, y + h / 2.0);
    rt.secondary_up(x + w / 2.0, y + h / 2.0);
    settle(rt, woken);
}

/// Presses `key` and draws what it changed.
pub(crate) fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

/// Types `typed` as a key of its own, with Shift when it is a capital.
pub(crate) fn type_key(rt: &mut Runtime<App>, typed: char) {
    let mods = Mods { shift: typed.is_uppercase(), ..Mods::default() };
    press(rt, Key::Text(typed.to_string()), mods);
}

/// Types `text` at once, as a paste or an input method gives it.
pub(crate) fn type_text(rt: &mut Runtime<App>, text: &str) {
    rt.key(KeyEvent { key: Key::Text(text.to_owned()), mods: Mods::default() });
    rt.frame(1.0 / 60.0);
}

/// ⌘ on a Mac, Ctrl elsewhere.
pub(crate) fn command() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

/// ⇧⌘ on a Mac, Ctrl+Shift elsewhere.
pub(crate) fn shift_command() -> Mods {
    Mods { shift: true, ..command() }
}

/// Whether what is typed goes into a text field.
pub(crate) fn typing(rt: &mut Runtime<App>) -> bool {
    let mut focused = false;
    rt.update(|_, tx| focused = tx.text_focused());
    focused
}

/// The text the window shows, everything but what is on its way out.
pub(crate) fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter(|element| !element.exiting).filter_map(|element| element.text).collect()
}

/// Whether any text the window shows holds `part`.
pub(crate) fn shows(rt: &Runtime<App>, part: &str) -> bool {
    texts(rt).iter().any(|text| text.contains(part))
}

/// The address composer `id` writes from, as its From menu names it.
pub(crate) fn sent_from(rt: &Runtime<App>, id: u32) -> String {
    let tree = rt.accessibility_tree();
    let key = format!("composer-{id}-from-trigger");
    let (_, node) = tree.nodes.iter().find(|(_, node)| node.author_id() == Some(key.as_str())).expect("a From menu");
    node.value().expect("the address chosen").to_owned()
}

/// A grey picture `width` by `height` pixels, as a PNG.
pub(crate) fn photograph(width: u32, height: u32) -> Vec<u8> {
    let pixels = vec![0x80; width as usize * height as usize * 4];
    rune::Pixels::from_rgba(width, height, pixels).to_png().unwrap()
}

/// What the notices showing say, oldest first, each with its id.
pub(crate) fn told(rt: &Runtime<App>) -> Vec<(u64, String)> {
    rt.state.notices.showing().map(|(id, notice)| (id, notice.text().to_owned())).collect()
}

/// What the notices showing say, oldest first.
pub(crate) fn said(rt: &Runtime<App>) -> Vec<String> {
    told(rt).into_iter().map(|(_, said)| said).collect()
}

/// The messages the list shows, in its order.
pub(crate) fn rows(app: &App) -> Vec<MessageId> {
    message_list::rows(app).to_vec()
}

/// An app with `scope` open and its first message read.
pub(crate) fn reading(scope: Scope) -> (App, MessageId) {
    let mut app = demo();
    app.open_scope(scope);
    let first = rows(&app)[0];
    app.open_message(first);
    (app, first)
}
