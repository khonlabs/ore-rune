use ore_core::NoteId;
use ore_ui::window::Ground;
use ore_ui::{Contrast, Theme, icons};
use rune::{Cx, Env, Runtime, col, el, icon, row, text};

use super::*;

struct Host {
    theme: Theme,
    workspace: Workspace,
    /// What was asked of the host, in order.
    asked: Vec<Asked>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    NewTab,
    Show(TabId),
    CloseTab(TabId),
    ClosePane(Shows),
    Go(Way),
    Add(Adds),
}

impl WorkspaceHost for Host {
    fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    fn workspace_mut(&mut self) -> &mut Workspace {
        &mut self.workspace
    }

    fn face(&self, shows: Shows, _: &Scheme) -> Face {
        Face { title: format!("{shows:?}"), mark: icon(&icons::MAIL, 16.0), detail: None, named: true }
    }

    fn tab_face(&self, tab: &Tab, scheme: &Scheme) -> Face {
        self.face(tab.panes()[0].shows, scheme)
    }

    fn tools(&self, shows: Shows, _: &Scheme, _: &mut Vec<El>) -> Option<El> {
        (shows == NOTE).then(|| el().key("note-tools").size(TOOLS, 24.0))
    }

    fn body(&self, shows: Shows, _: &Scheme, _: &mut Vec<El>) -> El {
        el().w_full().h_full().child(text(format!("What {shows:?} says")))
    }

    fn closing_hint(&self, _: &Pane) -> Option<String> {
        None
    }

    fn new_tab(&mut self) {
        self.asked.push(Asked::NewTab);
    }

    fn show_tab(&mut self, tab: TabId) {
        self.asked.push(Asked::Show(tab));
    }

    fn close_tab(&mut self, tab: TabId) {
        self.asked.push(Asked::CloseTab(tab));
    }

    fn close_pane(&mut self, shows: Shows) {
        self.asked.push(Asked::ClosePane(shows));
        self.workspace.close(shows);
    }

    fn minimize_pane(&mut self, shows: Shows) {
        if let Some(pane) = self.workspace.tab().pane_showing(shows) {
            self.workspace.minimize(pane);
        }
    }

    fn go(&mut self, way: Way) {
        self.asked.push(Asked::Go(way));
    }

    fn add(&mut self, what: Adds) {
        self.asked.push(Asked::Add(what));
    }
}

const NOTE: Shows = Shows::Note(NoteId(1));
const WIDE: f32 = 1400.0;
/// How wide what a note puts in its bar is.
const TOOLS: f32 = 120.0;

fn draw(host: &Host, cx: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(true, Contrast::Standard);
    let k = &scheme.kit;
    let mut layer = Vec::new();
    let width = cx.window_size().0;
    let fit = Fit::of(host.workspace.tab(), width);
    let adding = vec![
        vec![Addition { what: Adds::Note, title: "Note", glyph: &icons::NOTE, hint: None, beta: false }],
        vec![Addition { what: Adds::Message, title: "Message", glyph: &icons::COMPOSE, hint: None, beta: false }],
    ];
    let bar = row()
        .w_full()
        .h(44.0)
        .child(ways(host, k, [None, None]))
        .child(el().grow(1.0).min_w(0.0).child(strip(host, scheme, None)))
        .children(away(host, &fit, scheme))
        .child(button(host, adding, k, &mut layer));
    let ground = Ground { window: k.c.bg_deep, pane: k.c.bg_base };
    let panes = panes(host, &fit, scheme, ground, &mut layer);
    rune_kit::root(col().w_full().h_full().child(bar).child(el().w_full().grow(1.0).min_h(0.0).child(panes)), layer)
}

/// A window `width` wide whose tab shows `shows`.
fn window(shows: &[Shows], width: f32) -> Runtime<Host> {
    let mut workspace = Workspace::default();
    for what in [Shows::List, Shows::Page].into_iter().filter(|what| !shows.contains(what)) {
        workspace.close(what);
    }
    for &what in shows {
        workspace.open(what);
    }
    let host = Host { theme: Theme::ore(), workspace, asked: Vec::new() };
    let mut rt = Runtime::new(host, draw, (width, 700.0), Env { system_dark: true, scale: 1.0 });
    rest(&mut rt);
    rt
}

fn rest(rt: &mut Runtime<Host>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    rt.click(key);
    rest(rt);
}

fn pane(rt: &Runtime<Host>, shows: Shows) -> PaneId {
    rt.state.workspace.tab().pane_showing(shows).expect("the tab has it")
}

/// Where the pane of `shows` lies along the row, and how wide it is.
fn lies(rt: &Runtime<Host>, shows: Shows) -> (f32, f32) {
    let ([x, _, width, _], _) = rt.presented(&pane(rt, shows).key("pane")).expect("it shows");
    (x, width)
}

#[test]
fn panes_lie_side_by_side_and_one_alone_has_no_frame() {
    let rt = window(&[Shows::List, Shows::Page], WIDE);
    let (list, page) = (lies(&rt, Shows::List), lies(&rt, Shows::Page));
    assert!(list.0 + list.1 <= page.0, "{list:?} then {page:?}");
    assert!(rt.find(&pane(&rt, Shows::List).key("close")).is_some());

    let rt = window(&[Shows::Page], WIDE);
    assert_eq!(lies(&rt, Shows::Page), (0.0, WIDE), "a page in a browser fills the window");
    assert!(rt.find(&pane(&rt, Shows::Page).key("close")).is_none());
    assert!(rt.find(&pane(&rt, Shows::Page).key("grip")).is_none(), "there is nothing to carry it past");
}

#[test]
fn a_pane_put_away_waits_in_the_bar_and_comes_back_with_a_press() {
    let mut rt = window(&[Shows::List, Shows::Page, NOTE], WIDE);
    let note = pane(&rt, NOTE);
    click(&mut rt, &note.key("minimize"));
    assert!(rt.find(&note.key("pane")).is_none());
    click(&mut rt, &note.key("pill"));
    assert!(rt.find(&note.key("pane")).is_some() && rt.find(&note.key("pill")).is_none());
}

#[test]
fn the_last_one_in_view_is_closed_and_put_away_as_any_other_while_more_wait() {
    // Others wait for want of room: it can be put away for one of them, or closed.
    let mut rt = window(&[Shows::List, Shows::Page, NOTE], 320.0);
    let note = pane(&rt, NOTE);
    assert!(rt.find(&pane(&rt, Shows::Page).key("pane")).is_none(), "there is room for one");
    assert!(rt.find(&note.key("grip")).is_none(), "there is nothing to carry it past");
    assert!(rt.find(&note.key("close")).is_some());
    click(&mut rt, &note.key("minimize"));
    let page = pane(&rt, Shows::Page);
    assert!(rt.find(&page.key("pane")).is_some() && rt.find(&note.key("pill")).is_some());

    // Once the others were all put away, it can only be closed: a tab shows something.
    let mut rt = window(&[Shows::Page, NOTE], WIDE);
    let (page, note) = (pane(&rt, Shows::Page), pane(&rt, NOTE));
    click(&mut rt, &page.key("minimize"));
    assert!(rt.find(&note.key("minimize")).is_none());
    click(&mut rt, &note.key("close"));
    assert!(rt.find(&page.key("pane")).is_some(), "what was put away shows in its place");
}

#[test]
fn a_bars_buttons_keep_their_room_and_its_name_is_cut_short_before_them() {
    for width in [320.0, 620.0, 700.0, WIDE] {
        let rt = window(&[Shows::Page, NOTE], width);
        let note = pane(&rt, NOTE);
        let at = |key: &str| {
            let found = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key));
            found.unwrap_or_else(|| panic!("{width}: {key} shows")).rect
        };
        let (title, tools, close) = (at(&note.key("title")), at("note-tools"), at(&note.key("close")));
        assert!(title[0] + title[2] <= tools[0], "{width}: {title:?} ends before {tools:?}");
        assert!(tools[2] == TOOLS && tools[0] + tools[2] <= close[0], "{width}: {tools:?} before {close:?}");
        let (x, wide) = lies(&rt, NOTE);
        assert!(close[0] + close[2] <= x + wide, "{width}: {close:?} within the pane");
    }
}

#[test]
fn in_a_window_too_narrow_for_all_those_used_last_show_and_the_rest_wait() {
    let rt = window(&[Shows::List, Shows::Page, NOTE], 700.0);
    assert!(rt.find(&pane(&rt, NOTE).key("pane")).is_some(), "opened last");
    assert!(rt.find(&pane(&rt, Shows::List).key("pill")).is_some());
}

#[test]
fn a_pane_is_carried_past_its_neighbour_by_its_grip() {
    let mut rt = window(&[Shows::List, Shows::Page], WIDE);
    let list = pane(&rt, Shows::List);
    let ([x, y, w, h], _) = rt.presented(&list.key("grip")).expect("it has a grip");
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for step in 1..=10 {
        rt.pointer_move(x + 90.0 * step as f32, y);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(x + 900.0, y);
    rest(&mut rt);
    assert!(lies(&rt, Shows::Page).0 < lies(&rt, Shows::List).0, "the page steps aside for it");
}

#[test]
fn pressing_in_a_pane_makes_it_the_one_the_keys_act_on() {
    let mut rt = window(&[Shows::List, Shows::Page], WIDE);
    assert_eq!(rt.state.workspace.tab().focused().unwrap().shows, Shows::Page);
    let (x, width) = lies(&rt, Shows::List);
    rt.pointer_move(x + width / 2.0, 400.0);
    rt.pointer_down(x + width / 2.0, 400.0);
    rt.pointer_up(x + width / 2.0, 400.0);
    rest(&mut rt);
    assert_eq!(rt.state.workspace.tab().focused().unwrap().shows, Shows::List);
}

#[test]
fn closing_a_pane_asks_the_host_for_what_it_holds() {
    let mut rt = window(&[Shows::Page, NOTE], WIDE);
    let close = pane(&rt, NOTE).key("close");
    click(&mut rt, &close);
    assert_eq!(rt.state.asked, [Asked::ClosePane(NOTE)]);
}

#[test]
fn add_offers_what_there_is_and_closes_once_chosen() {
    let mut rt = window(&[Shows::Page], WIDE);
    click(&mut rt, "add");
    assert!(rt.find("add-message").is_some());
    click(&mut rt, "add-note");
    assert_eq!(rt.state.asked, [Asked::Add(Adds::Note)]);
    assert!(rt.find("add-note").is_none());
}

#[test]
fn the_strip_goes_to_a_tab_and_opens_another() {
    let mut rt = window(&[Shows::List, Shows::Page], WIDE);
    let first = rt.state.workspace.tab().id;
    rt.update(|host, _| {
        host.workspace.open_tab(&[], Place::default(), Place::default());
    });
    rest(&mut rt);
    click(&mut rt, &format!("t-{}", first.name()));
    click(&mut rt, "new-tab");
    assert_eq!(rt.state.asked, [Asked::Show(first), Asked::NewTab]);
}

#[test]
fn the_ways_are_off_until_there_is_somewhere_to_go() {
    let mut rt = window(&[Shows::List, Shows::Page], WIDE);
    click(&mut rt, "back");
    assert!(rt.state.asked.is_empty(), "it has been nowhere yet");
    let visit = |message| Visit { scope: ore_core::Scope::AllInboxes, open: Some(ore_core::MessageId(message)) };
    rt.update(|host, _| {
        host.workspace.follow(visit(1));
        host.workspace.follow(visit(2));
    });
    rest(&mut rt);
    click(&mut rt, "back");
    assert_eq!(rt.state.asked, [Asked::Go(Way::Back)]);
}
