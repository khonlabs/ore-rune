//! Ore in a headless window for tests, driven as the person drives it: by element keys, clicks
//! and key presses.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use ore_core::{MessageId, Scope};
use ore_feature_message_list as message_list;
use ore_feature_sidebar as sidebar;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

use crate::app::fake_web::FakeWeb;
use crate::app::{App, Half};

/// Ore on the demo, its pictures on the web coming from nowhere.
pub(crate) fn demo() -> App {
    App::demo(Arc::new(FakeWeb::default()), None)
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
    let mut rt = rune::App::new(crate::spec()).init(move || app).headless_runtime(size, env);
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

/// Goes to `half` of the window by the dock, as the person does: the calendar's place, or, for
/// the mail, the place of the scope it was left on (Mailboxes, where that is an account's own
/// mailbox), and lets what that asked for come in and the half's sidebar come to rest.
pub(crate) fn go_to(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, half: Half) {
    // What moves in, as a half of the window does, rests before the press.
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let place = match half {
        Half::Calendar => "place-calendar".to_owned(),
        Half::Mail if sidebar::has_place(rt.state.scope) => sidebar::place_key(rt.state.scope),
        Half::Mail => "place-mailboxes".to_owned(),
    };
    click(rt, woken, &place);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// Calls the mail's sidebar up over the page from the dock, where it isn't, and lets it come to
/// rest: what it holds can be pressed then.
pub(crate) fn call_sidebar(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>) {
    if !rt.state.floating_sidebar.is_peeking() {
        click(rt, woken, "place-mailboxes");
    }
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// Whether the dock marks its Mailboxes place: something in the sidebar waits for the person.
pub(crate) fn marked(rt: &Runtime<App>) -> bool {
    let place = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("place-mailboxes"));
    place.expect("the dock's Mailboxes").label.as_deref() == Some(crate::shell::MAILBOXES_WAITING)
}

/// Clicks `key` in the mail's sidebar, called up for it, and lets what that asked for come in.
pub(crate) fn click_in_sidebar(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, key: &str) {
    call_sidebar(rt, woken);
    click(rt, woken, key);
    // The sidebar goes once a place in it is chosen.
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// Presses the tab labelled `label`, a segment of a switch or of a panel's tabs, and lets what
/// that asked for come in.
pub(crate) fn press_tab(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, label: &str) {
    tap_tab(rt, label);
    settle(rt, woken);
}

/// Presses the tab labelled `label` and draws the first frame of what that changed.
pub(crate) fn tap_tab(rt: &mut Runtime<App>, label: &str) {
    // What moves in, as a half of the window does, rests before the press.
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let tab = rt.elements().into_iter().find(|e| !e.exiting && e.role == "tab" && e.label.as_deref() == Some(label));
    let [x, y, w, h] = tab.unwrap_or_else(|| panic!("a tab is labelled {label}")).rect;
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

/// Clicks `key` and lets what that asked for come in.
pub(crate) fn click(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, key: &str) {
    rt.click(key);
    settle(rt, woken);
}

/// Clicks the message `id` in the list, a card of the board or a row of the queue, scrolled to
/// first where it lies past the fold, as the person would, and lets what that asked for come in.
pub(crate) fn click_message(rt: &mut Runtime<App>, woken: &mpsc::Receiver<()>, id: MessageId) {
    let key = format!("message-{}", id.0);
    let scrolls = |key: &str| key.starts_with("message-scroll-") || key.starts_with("message-board-");
    for _ in 0..40 {
        let live = |found: &dyn Fn(&str) -> bool| {
            rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(found)).map(|e| e.rect)
        };
        let [x, top, wide, tall] = live(&scrolls).expect("the list scrolls");
        // A message far down the list isn't laid out yet: a page further, then.
        let ahead = match live(&|found| found == key) {
            Some([_, y, _, h]) if y >= top && y + h <= top + tall => break,
            Some([_, y, ..]) if y < top => top - y,
            Some([_, y, _, h]) => top + tall - (y + h),
            None => -tall,
        };
        rt.wheel(x + wide / 2.0, top + tall / 2.0, ahead);
        rt.frame(1.0);
        settle(rt, woken);
    }
    click(rt, woken, &key);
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

/// What the notices showing say, oldest first, each with its id.
pub(crate) fn told(rt: &Runtime<App>) -> Vec<(u64, String)> {
    rt.state.notices.showing().map(|(id, notice)| (id, notice.text().to_owned())).collect()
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
