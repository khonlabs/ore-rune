use ore_core::document::{Block, Text};
use ore_core::{MailStore, Scope, fixture};
use rune::{ElementInfo, NativeView, Runtime};

use super::*;
use crate::tests::{Host, InWebView, open_anew, reading, settle};
use ore_core::renderer::Renderer;

/// Seconds from one frame to the next.
const FRAME: f64 = 1.0 / 60.0;

/// A page its sender designed, so many lines long.
fn designed(lines: usize) -> Document {
    let line = |n| Block::Paragraph(Text::plain(format!("Line {n}")));
    Document::new((0..lines).map(line).collect(), Vec::new()).drawn_in(ColorScheme::Light)
}

/// The newest message open, its page `document`, for a web view to show.
fn open(document: Document) -> (Runtime<Host>, MessageId) {
    let store: MailStore = fixture::demo();
    let message = store.messages_in(Scope::AllInboxes)[0];
    let mut rt = reading(store, Scope::AllInboxes, message, document);
    rt.update(|host, _| host.renderer = Renderer::WebView);
    settle(&mut rt);
    (rt, message)
}

/// The page in a web view, as far as `to`.
fn in_web_view(rt: &mut Runtime<Host>, message: MessageId, to: InWebView) {
    rt.update(|host, _| {
        let view = host.web_views.remove(&message).map_or_else(NativeView::new, |(view, _)| view);
        host.web_views.insert(message, (view, to));
    });
    settle(rt);
}

fn element(rt: &Runtime<Host>, part: &str, message: MessageId) -> Option<ElementInfo> {
    let key = format!("reader-{part}-{}", message.0);
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(&key) && !element.exiting)
}

/// How far down the conversation is scrolled.
fn scrolled(rt: &Runtime<Host>) -> f32 {
    rt.state.reader.scrolled.offset[1]
}

#[test]
fn ore_draws_a_page_until_its_web_view_has_it_drawn() {
    let (mut rt, message) = open(designed(3));
    assert_eq!(shown(&rt.state), [message]);
    let drawn = element(&rt, "body", message).expect("Ore draws it").rect;

    for (to, tall) in [(None, LOADING_HEIGHT), (Some(420.0), 420.0)] {
        in_web_view(&mut rt, message, InWebView::Loading(to));
        assert_eq!(element(&rt, "body", message).expect("still drawn").rect, drawn, "nothing moved");
        let views = rt.native_views();
        let [_, top, width, height] = views[0].rect;
        assert_eq!((views.len(), top, width, height), (1, drawn[1], drawn[2], tall), "as wide as it");
        assert_eq!(views[0].clip.expect("cut").map(f32::round)[3], UNSEEN_SHOWS, "and unseen");
        assert!(views[0].opacity <= UNSEEN_OPACITY && views[0].inert, "nor pressed");
    }

    in_web_view(&mut rt, message, InWebView::Shown(420.0));
    assert!(element(&rt, "body", message).is_none());
    let views = rt.native_views();
    assert_eq!((views.len(), views[0].rect[2], views[0].rect[3]), (1, drawn[2], 420.0));
    assert!(!views[0].inert && views[0].opacity == 1.0);
}

#[test]
fn the_app_hears_where_the_page_is_and_again_when_it_reads_otherwise() {
    let (mut rt, message) = open(designed(3));
    let (of, place) = *rt.state.placed.last().expect("placed");
    let page = element(&rt, "web-page", message).expect("placed").rect;
    assert_eq!((of, place.scheme, place.frame), (message, ColorScheme::Light, page));
    assert_eq!(place.paper, [255; 4], "white, as Ore draws it");

    // One that reads in both is another page in a dark window.
    let dark = ore_core::document::Windows {
        scheme: Some(ColorScheme::Dark),
        from: ore_core::document::Px::new(0.0),
        to: None,
    };
    let readings = vec![(dark, designed(3).drawn_in(ColorScheme::Dark))];
    let both = designed(3).with_readings(readings);
    rt.update(|host, _| {
        host.bodies.insert(message, Some(both));
        host.dark = true;
    });
    settle(&mut rt);
    let (_, place) = *rt.state.placed.last().expect("placed");
    assert_eq!((place.scheme, place.frame), (ColorScheme::Dark, page));
    assert!(place.paper[0] < 64 && place.ink[0] > 192, "light ink on a dark page: {place:?}");
}

#[test]
fn a_page_shows_under_what_is_asked_over_the_window_where_its_web_view_cant() {
    let (mut rt, message) = open(designed(3));
    in_web_view(&mut rt, message, InWebView::Shown(420.0));
    rt.update(|host, _| crate::open_on_message(host, message, None, rune::PointerPress { x: 400.0, y: 300.0 }));
    settle(&mut rt);
    assert!(element(&rt, "body", message).is_some(), "drawn behind the menu");
    assert_eq!(element(&rt, "web-page", message).expect("there").rect[3], 420.0, "in the room it had");
    assert!(rt.native_views().iter().all(|view| view.inert), "and nothing pressed in the web view");
}

#[test]
fn only_what_a_thread_shows_in_its_senders_design_is_for_a_web_view() {
    let (mut rt, message) = open(designed(3));
    rt.update(|host, _| host.conversation_view = ConversationView::Chat);
    assert!(shown(&rt.state).is_empty(), "a chat shows what was said");
    rt.update(|host, _| {
        host.conversation_view = ConversationView::Thread;
        host.renderer = Renderer::Automatic;
    });
    assert!(shown(&rt.state).is_empty(), "Ore draws all of it");
    rt.update(|host, _| drop(host.bodies.insert(message, Some(designed(3).read_in_part(true)))));
    assert_eq!(shown(&rt.state), [message], "but not of this");
    rt.update(|host, _| host.renderer = Renderer::Ore);
    assert!(shown(&rt.state).is_empty());
}

#[test]
fn the_wheel_over_a_web_view_moves_the_conversation() {
    let (mut rt, message) = open(designed(3));
    in_web_view(&mut rt, message, InWebView::Shown(3000.0));
    let turn = |rt: &mut Runtime<Host>, by, notched| rt.update(|host, tx| turn_wheel(host, by, notched, tx));

    turn(&mut rt, 40.0, false);
    turn(&mut rt, 20.0, false);
    rt.frame(FRAME);
    assert_eq!(scrolled(&rt), 60.0, "along with the fingers, at once");

    // Two notches before the first has glided anywhere.
    turn(&mut rt, 100.0, true);
    turn(&mut rt, 100.0, true);
    rt.frame(FRAME);
    assert!((60.0..260.0).contains(&scrolled(&rt)), "gliding");
    settle(&mut rt);
    assert_eq!(scrolled(&rt).round(), 260.0);

    turn(&mut rt, -9000.0, false);
    rt.frame(FRAME);
    assert_eq!(scrolled(&rt), 0.0, "no further than its top");
}

#[test]
fn a_message_folded_up_keeps_no_web_view() {
    let store = fixture::demo();
    let (open, other) = store
        .messages_in(Scope::AllInboxes)
        .into_iter()
        .find_map(|id| Some((id, *store.conversation(id).iter().find(|other| **other != id)?)))
        .expect("a conversation");
    let mut rt = reading(store, Scope::AllInboxes, open, designed(2));
    open_anew(&mut rt);
    rt.update(|host, _| {
        host.renderer = Renderer::WebView;
        host.bodies.insert(other, Some(designed(2)));
        host.reader.set_opened(other, true);
    });
    assert_eq!(shown(&rt.state).len(), 2);
    rt.update(|host, _| host.reader.set_opened(other, false));
    assert_eq!(shown(&rt.state), [open]);
}
