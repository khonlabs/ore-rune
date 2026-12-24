use rune::{ClipboardContent, ClipboardImage, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};

use super::*;
use crate::tests::{Host, click, command, only, rect, rest, settle, type_text, writing_new};

/// A picture's PNG header, all a clipboard's picture is checked for.
fn picture(width: u32, height: u32) -> ClipboardImage {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend(width.to_be_bytes());
    png.extend(height.to_be_bytes());
    ClipboardImage::from_png(png).unwrap()
}

/// A message saying "Our cat: ", with a picture so wide and tall pasted after it.
fn with_picture(width: u32, height: u32) -> Runtime<Host> {
    let mut rt = writing_new();
    rt.update(|host, _| {
        let id = host.dock.composers()[0].id;
        host.dock.writing_mut(id).unwrap().focus(Field::Body);
    });
    settle(&mut rt);
    type_text(&mut rt, "Our cat: ");
    rt.paste_content(ClipboardContent::new("").with_image(picture(width, height)));
    settle(&mut rt);
    rt
}

/// Presses the picture, `right` and `up` of the foot of the message's words.
fn press(rt: &mut Runtime<Host>, right: f32, up: f32) {
    let [x, y, _, height] = rect(rt, "composer-1-words");
    let (x, y) = (x + right, y + height - up);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// Pulls the handle at `corner` so far across and down, and lets go of it there.
fn pull(rt: &mut Runtime<Host>, corner: &str, by: [f32; 2]) {
    let [x, y] = hold(rt, corner, by);
    rt.pointer_up(x, y);
    settle(rt);
}

/// Takes hold of the handle at `corner`, and pulls it so far across and down: where to.
fn hold(rt: &mut Runtime<Host>, corner: &str, [across, down]: [f32; 2]) -> [f32; 2] {
    let (x, y) = rt.find(&format!("composer-1-picked-{corner}")).unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + across / 2.0, y + down / 2.0);
    rt.pointer_move(x + across, y + down);
    settle(rt);
    [x + across, y + down]
}

/// Where the message's words are, inside what their field pads them with.
fn words(rt: &Runtime<Host>) -> [f32; 4] {
    let [x, y, width, height] = rect(rt, "composer-1-body");
    let pad = space::SM;
    [x + pad, y + pad, width - 2.0 * pad, height - 2.0 * pad]
}

/// How wide the picture picked is to be sent.
fn width(rt: &Runtime<Host>) -> Option<u32> {
    only(rt).picked().expect("picked").width
}

fn shows(rt: &Runtime<Host>, key: &str) -> bool {
    rt.find(key).is_some()
}

#[test]
fn a_press_on_a_picture_picks_it_and_one_on_words_lets_go_of_it() {
    let mut rt = with_picture(300, 200);
    assert!(!shows(&rt, "composer-1-picked"), "the caret is after it");
    press(&mut rt, 100.0, 100.0);
    let [_, _, width, height] = rect(&rt, "composer-1-picked");
    assert_eq!([width, height], [300.0, 200.0]);
    assert!(shows(&rt, "composer-1-picture-bar"));
    assert!(shows(&rt, "composer-1-picture-small") && shows(&rt, "composer-1-picture-original"));
    assert!(!shows(&rt, "composer-1-picture-best-fit"), "it is no larger than that");

    press(&mut rt, 500.0, 20.0);
    assert!(!shows(&rt, "composer-1-picked"), "{:?}", only(&rt).edit(Field::Body).range());
}

#[test]
fn the_ring_goes_round_the_picture_wherever_its_line_is() {
    let mut rt = with_picture(300, 400);
    press(&mut rt, 100.0, 100.0);
    let [words_x, words_y, _, words_height] = words(&rt);
    let [x, y, _, height] = rect(&rt, "composer-1-picked");
    assert!(x > words_x, "after the words before it");
    assert!((y + height - (words_y + words_height)).abs() < 1.0, "its foot is its line's");
    // A line more over it moves it, and what goes round it.
    rt.update(|host, _| {
        let id = host.dock.composers()[0].id;
        let body = host.dock.edit_mut(id, Field::Body).unwrap();
        let (start, end) = body.range();
        body.set_caret(0);
        body.insert("Hello\n");
        body.set_selection(start + 6, end + 6);
    });
    settle(&mut rt);
    let moved = rect(&rt, "composer-1-picked");
    rest(&mut rt);
    assert_eq!(rect(&rt, "composer-1-picked"), moved, "at once, as the words do");
    let [_, words_y, _, words_height] = words(&rt);
    assert_eq!(moved[0], x);
    assert!((moved[1] + moved[3] - (words_y + words_height)).abs() < 1.0);
}

#[test]
fn the_keyboard_picks_a_picture_by_selecting_it() {
    let mut rt = with_picture(300, 200);
    rt.key(KeyEvent { key: Key::Left, mods: Mods { shift: true, ..Mods::default() } });
    settle(&mut rt);
    assert!(shows(&rt, "composer-1-picked"));
    rt.key(KeyEvent { key: Key::Backspace, mods: Mods::default() });
    settle(&mut rt);
    assert!(!shows(&rt, "composer-1-picked"));
    assert_eq!(only(&rt).draft.text, "Our cat: ");
}

#[test]
fn its_bar_gives_it_the_sizes_gmail_does_and_takes_it_out() {
    let mut rt = with_picture(1200, 800);
    press(&mut rt, 100.0, 100.0);
    assert_eq!(width(&rt), Some(480), "as it went in");
    for (button, is) in [("small", Some(160)), ("original", None), ("best-fit", Some(480))] {
        click(&mut rt, &format!("composer-1-picture-{button}"));
        assert_eq!(width(&rt), is, "{button}, and it stays picked");
        let round = rect(&rt, "composer-1-picked");
        rest(&mut rt);
        assert_eq!(rect(&rt, "composer-1-picked"), round, "round it as it changes, gliding nowhere");
    }
    command(&mut rt, Key::Command('z'), false, false);
    press(&mut rt, 100.0, 100.0);
    assert_eq!(width(&rt), None, "a size is one step to undo");
    let [_, _, shown, _] = rect(&rt, "composer-1-picked");
    let [_, _, column, _] = words(&rt);
    assert_eq!(shown, column, "at its own size, no wider than the message");

    click(&mut rt, "composer-1-picture-remove");
    assert_eq!(only(&rt).draft.text, "Our cat: ");
    assert!(!shows(&rt, "composer-1-picture-bar"));
}

#[test]
fn a_corner_pulled_gives_it_a_size_as_it_is_let_go_of() {
    let mut rt = with_picture(300, 200);
    press(&mut rt, 100.0, 100.0);
    let [x, y] = hold(&mut rt, "bottom-right", [-150.0, -100.0]);
    assert_eq!(width(&rt), None, "not while it is held");
    let [_, _, shown, tall] = rect(&rt, "composer-1-picked");
    assert_eq!([shown, tall], [150.0, 100.0], "though it shows so");
    assert!(!shows(&rt, "composer-1-picture-bar"), "nothing in the way of it");
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(width(&rt), Some(150));
    assert!(shows(&rt, "composer-1-picture-bar"));

    pull(&mut rt, "top-right", [150.0, -100.0]);
    assert_eq!(width(&rt), Some(300), "as far as its corner went, whichever that is");
    pull(&mut rt, "bottom-right", [2000.0, 0.0]);
    let [_, _, column, _] = words(&rt);
    assert_eq!(width(&rt), Some(column as u32), "no wider than the message");

    hold(&mut rt, "top-right", [-100.0, 0.0]);
    let escape = |pressed| PhysicalInput::Key {
        key: PhysicalKeyCode::Escape,
        mods: Mods::default(),
        pressed,
        repeat: false,
        text: None,
        consumed_mods: Mods::default(),
    };
    rt.physical_input(escape(true));
    rt.physical_input(escape(false));
    settle(&mut rt);
    assert_eq!(width(&rt), Some(column as u32), "Escape has it as it was");
    assert_eq!(rect(&rt, "composer-1-picked")[2], column);
}

#[test]
fn a_pull_keeps_the_pictures_shape_and_comes_to_nothing_when_cancelled() {
    let foot = Corner { right: true, foot: true };
    let mut sizing = Sizing::Still;
    assert_eq!(sizing.step(Event::Took([300.0, 200.0])), None);
    assert_eq!(sizing.step(Event::Pulled { corner: foot, by: [30.0, 20.0], column: 500.0 }), None);
    assert_eq!(sizing.width(), Some(330.0));
    sizing.step(Event::Pulled { corner: foot, by: [-20.0, 30.0], column: 500.0 });
    assert_eq!(sizing.width(), Some(300.0), "across its shape, it goes nowhere");
    sizing.step(Event::Pulled { corner: foot, by: [-900.0, -600.0], column: 500.0 });
    assert_eq!(sizing.width(), Some(LEAST), "no narrower than its handles");
    assert_eq!(sizing.step(Event::Cancelled), None);
    assert_eq!(sizing, Sizing::Still);

    sizing.step(Event::Took([300.0, 200.0]));
    assert_eq!(sizing.step(Event::LetGo), None, "a press alone gives no size");
    assert_eq!(sizing.step(Event::LetGo), None);
}

#[test]
fn the_bar_lies_where_all_of_it_is_seen() {
    let page = [100.0, 500.0];
    assert_eq!(Lies::of([120.0, 300.0], page), Some(Lies::Under));
    assert_eq!(Lies::of([120.0, 490.0], page), Some(Lies::Within), "no room under it");
    assert_eq!(Lies::of([20.0, 900.0], page), Some(Lies::Within), "taller than the page");
    assert_eq!(Lies::of([460.0, 490.0], page), Some(Lies::Above), "small, at the page's foot");
    assert_eq!(Lies::of([510.0, 700.0], page), None, "out of sight");
    let mut rt = with_picture(300, 2000);
    press(&mut rt, 100.0, 100.0);
    let [_, page_top, _, page_height] = rect(&rt, "composer-1-page");
    let [_, top, _, height] = rect(&rt, "composer-1-picture-bar");
    assert!(top >= page_top && top + height <= page_top + page_height);
}

#[test]
fn nothing_goes_round_a_picture_while_the_assistant_writes() {
    let mut rt = with_picture(300, 200);
    rt.update(|host, _| host.assistant = crate::tests::offering(ore_ai::Offer::Ready));
    settle(&mut rt);
    click(&mut rt, "composer-1-assist");
    press(&mut rt, 100.0, 100.0);
    assert!(shows(&rt, "composer-1-picked"));
    click(&mut rt, "composer-1-assist-write");
    assert!(only(&rt).assist.is_working());
    assert!(!shows(&rt, "composer-1-picked"));
}
