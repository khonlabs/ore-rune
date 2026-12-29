use ore_core::{MessageId, Selection};
use ore_ui::surface::LINE;
use ore_ui::{Contrast, PaneStyle, Theme, icons};
use rune::{Cx, Env, Runtime, col, el, icon, row, text};

use super::*;

struct Host {
    theme: Theme,
    panes: PaneStyle,
    workspace: Workspace,
    /// What was asked of the host, in order.
    asked: Vec<Asked>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    NewTab,
    Show(TabId),
    CloseTab(TabId),
    TabsSetting,
    OpenPane(Shows),
    ClosePane(Shows),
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
        self.face(tab.focused().expect("a tab shows something").shows, scheme)
    }

    fn tools(&self, shows: Shows, _: &Scheme, _: &mut Vec<El>) -> Option<El> {
        (shows == Shows::Chat).then(|| el().key("chat-tools").size(TOOLS, 24.0))
    }

    fn body(&self, shows: Shows, scheme: &Scheme, _: &mut Vec<El>) -> El {
        let page = el().key(format!("{shows:?}-page")).w_full().h_full().fill(scheme.page());
        page.child(text(format!("What {shows:?} says")))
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

    fn show_tabs_setting(&mut self, _: &mut Tx) {
        self.asked.push(Asked::TabsSetting);
    }

    fn open_pane(&mut self, shows: Shows) {
        self.asked.push(Asked::OpenPane(shows));
    }

    fn close_pane(&mut self, shows: Shows) {
        self.asked.push(Asked::ClosePane(shows));
        self.workspace.close(shows);
    }
}

const WIDE: f32 = 1400.0;
/// How wide what the chat puts in its bar is.
const TOOLS: f32 = 120.0;

fn draw(host: &Host, cx: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(true, Contrast::Standard, host.panes);
    let k = &scheme.kit;
    let mut layer = Vec::new();
    let width = cx.window_size().0;
    let fit = Fit::of(host.workspace.tab(), width, host.panes.gap());
    let every = [("Assistant", Shows::Chat), ("Calendar", Shows::Calendar)];
    let lacks = every.into_iter().filter(|(_, shows)| host.workspace.tab().pane_showing(*shows).is_none());
    let additions = lacks.map(|(title, shows)| Addition { shows, title, glyph: &icons::MAIL, hint: None }).collect();
    let bar = row()
        .w_full()
        .h(44.0)
        .child(el().grow(1.0).min_w(0.0).child(strip(host, scheme, None, &mut layer)))
        .children(away(host, &fit, scheme))
        .child(button(host, additions, k, &mut layer));
    let panes = panes(host, &fit, scheme, &mut layer);
    rune_kit::root(col().w_full().h_full().child(bar).child(el().w_full().grow(1.0).min_h(0.0).child(panes)), layer)
}

/// A window `width` wide whose tab shows `shows`, set apart.
fn window(shows: &[Shows], width: f32) -> Runtime<Host> {
    window_of(PaneStyle::Separate, shows, width)
}

/// A window `width` wide whose tab shows `shows`, meeting as `panes` has them.
fn window_of(panes: PaneStyle, shows: &[Shows], width: f32) -> Runtime<Host> {
    let mut workspace = Workspace::default();
    for &what in shows {
        workspace.open(what);
    }
    if !shows.contains(&Shows::List) {
        workspace.close(Shows::List);
    }
    let host = Host { theme: Theme::ore(), panes, workspace, asked: Vec::new() };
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
fn what_a_pane_shows_is_told_what_it_lies_on() {
    let page = |panes, shows: &[Shows]| {
        let rt = window_of(panes, shows, WIDE);
        rt.elements().iter().find(|element| element.key.as_deref() == Some("Page-page")).expect("it shows").fill
    };
    let theme = Theme::ore();
    let scheme = theme.scheme(true, Contrast::Standard, PaneStyle::Separate);
    let (pane, window) = (scheme.kit.c.bg_base, scheme.ground());
    assert_ne!(pane, window);
    assert_eq!(page(PaneStyle::Separate, &[Shows::List, Shows::Page]), pane, "in a frame of its own");
    assert_eq!(page(PaneStyle::Separate, &[Shows::Page]), window, "alone it has none, and the window shows");
    for shows in [&[Shows::Page][..], &[Shows::List, Shows::Page]] {
        assert_eq!(page(PaneStyle::Joined, shows), pane, "joined, the window is of one surface with the panes");
    }
}

#[test]
fn the_list_alone_fills_the_window_and_the_page_comes_beside_it_as_a_message_opens() {
    let mut rt = window(&[Shows::List], WIDE);
    let list = pane(&rt, Shows::List);
    assert_eq!(lies(&rt, Shows::List), (0.0, WIDE));
    assert!(rt.find(&list.key("close")).is_none(), "there is nothing beside it");

    let choose = |rt: &mut Runtime<Host>, selection: Selection| {
        rt.update(|host, _| host.workspace.follow(&selection));
        rest(rt);
    };
    choose(&mut rt, Selection::One(MessageId(1)));
    let (beside, page) = (lies(&rt, Shows::List), lies(&rt, Shows::Page));
    assert!(beside.0 + beside.1 <= page.0 && beside.1 < page.1, "{beside:?} then {page:?}");
    let page = pane(&rt, Shows::Page);

    choose(&mut rt, Selection::Closed(MessageId(1)));
    assert_eq!(lies(&rt, Shows::List), (0.0, WIDE));
    assert!(rt.find(&page.key("pane")).is_none() && rt.find(&page.key("pill")).is_none(), "nor waits in the bar");
}

#[test]
fn joined_panes_meet_edge_to_edge_at_a_line_that_takes_the_pointer_as_wide_as_a_gap() {
    let mut rt = window_of(PaneStyle::Joined, &[Shows::List, Shows::Page], WIDE);
    let (list, page) = (lies(&rt, Shows::List), lies(&rt, Shows::Page));
    assert_eq!(list.0, 0.0);
    assert!((list.0 + list.1 + LINE - page.0).abs() < 0.01, "a line between: {list:?} then {page:?}");
    assert!((page.0 + page.1 - WIDE).abs() < 0.01, "and nothing past the last");

    let ([x, y, w, h], _) = rt.presented("panes-divider-0").expect("the line is there");
    assert!(w > 4.0 * LINE, "it takes the pointer wider than it is drawn: {w}");
    assert!((x + w / 2.0 - (page.0 - LINE / 2.0)).abs() < 0.01, "centred on the line");
    // Taken a little off the line, over the list, it still shares the width anew.
    let (at, mid) = (x + 1.0, y + h / 2.0);
    rt.pointer_move(at, mid);
    rt.pointer_down(at, mid);
    for step in 1..=10 {
        rt.pointer_move(at - 10.0 * step as f32, mid);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(at - 100.0, mid);
    rest(&mut rt);
    let (narrower, wider) = (lies(&rt, Shows::List), lies(&rt, Shows::Page));
    assert!((narrower.1 - (list.1 - 100.0)).abs() < 1.0, "{list:?} became {narrower:?}");
    assert!((narrower.0 + narrower.1 + LINE - wider.0).abs() < 0.01, "and they still meet at the line");
}

#[test]
fn a_pane_put_away_waits_in_the_bar_and_comes_back_with_a_press() {
    let mut rt = window(&[Shows::List, Shows::Page, Shows::Chat], WIDE);
    let chat = pane(&rt, Shows::Chat);
    click(&mut rt, &chat.key("minimize"));
    assert!(rt.find(&chat.key("pane")).is_none());
    click(&mut rt, &chat.key("pill"));
    assert!(rt.find(&chat.key("pane")).is_some() && rt.find(&chat.key("pill")).is_none());
}

#[test]
fn the_last_one_in_view_is_closed_and_put_away_as_any_other_while_more_wait() {
    // Others wait for want of room: it can be put away for one of them, or closed.
    let mut rt = window(&[Shows::List, Shows::Page, Shows::Chat], 320.0);
    let chat = pane(&rt, Shows::Chat);
    assert!(rt.find(&pane(&rt, Shows::Page).key("pane")).is_none(), "there is room for one");
    assert!(rt.find(&chat.key("grip")).is_none(), "there is nothing to carry it past");
    assert!(rt.find(&chat.key("close")).is_some());
    click(&mut rt, &chat.key("minimize"));
    let page = pane(&rt, Shows::Page);
    assert!(rt.find(&page.key("pane")).is_some() && rt.find(&chat.key("pill")).is_some());

    // Once the others were all put away, it can only be closed: a tab shows something.
    let mut rt = window(&[Shows::Page, Shows::Chat], WIDE);
    let (page, chat) = (pane(&rt, Shows::Page), pane(&rt, Shows::Chat));
    click(&mut rt, &page.key("minimize"));
    assert!(rt.find(&chat.key("minimize")).is_none());
    click(&mut rt, &chat.key("close"));
    assert!(rt.find(&page.key("pane")).is_some(), "what was put away shows in its place");
}

#[test]
fn a_bars_buttons_keep_their_room_and_its_name_is_cut_short_before_them() {
    for width in [320.0, 620.0, 700.0, WIDE] {
        let rt = window(&[Shows::Page, Shows::Chat], width);
        let chat = pane(&rt, Shows::Chat);
        let at = |key: &str| {
            let found = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key));
            found.unwrap_or_else(|| panic!("{width}: {key} shows")).rect
        };
        let (title, tools, close) = (at(&chat.key("title")), at("chat-tools"), at(&chat.key("close")));
        assert!(title[0] + title[2] <= tools[0], "{width}: {title:?} ends before {tools:?}");
        assert!(tools[2] == TOOLS && tools[0] + tools[2] <= close[0], "{width}: {tools:?} before {close:?}");
        let (x, wide) = lies(&rt, Shows::Chat);
        assert!(close[0] + close[2] <= x + wide, "{width}: {close:?} within the pane");
    }
}

#[test]
fn in_a_window_too_narrow_for_all_those_used_last_show_and_the_rest_wait() {
    let rt = window(&[Shows::List, Shows::Page, Shows::Chat], 700.0);
    assert!(rt.find(&pane(&rt, Shows::Chat).key("pane")).is_some(), "opened last");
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
    let mut rt = window(&[Shows::Page, Shows::Chat], WIDE);
    let close = pane(&rt, Shows::Chat).key("close");
    click(&mut rt, &close);
    assert_eq!(rt.state.asked, [Asked::ClosePane(Shows::Chat)]);
}

#[test]
fn add_pane_offers_those_the_tab_lacks_and_closes_once_one_is_chosen() {
    let mut rt = window(&[Shows::Page], WIDE);
    click(&mut rt, "add-pane");
    assert!(rt.find("add-calendar").is_some());
    click(&mut rt, "add-chat");
    assert_eq!(rt.state.asked, [Asked::OpenPane(Shows::Chat)]);
    assert!(rt.find("add-chat").is_none());

    let mut rt = window(&[Shows::Page, Shows::Chat, Shows::Calendar], WIDE);
    let button = rt.elements().into_iter().find(|element| element.key.as_deref() == Some("add-pane"));
    assert!(button.expect("the button stays").disabled, "there is none to open");
    click(&mut rt, "add-pane");
    assert!(rt.find("add-pane-menu").is_none());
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

/// Right-clicks the middle of `key`, and lets what that asked for come in.
fn right_click(rt: &mut Runtime<Host>, key: &str) {
    let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("{key} shows"));
    rt.secondary_down(x + w / 2.0, y + h / 2.0);
    rt.secondary_up(x + w / 2.0, y + h / 2.0);
    rest(rt);
}

#[test]
fn a_right_click_on_a_tab_or_beside_them_opens_the_strips_menu() {
    let mut rt = window(&[Shows::List, Shows::Page], WIDE);
    let tab = format!("t-{}", rt.state.workspace.tab().id.name());
    right_click(&mut rt, &tab);
    assert!(rt.find("tabs-menu-turn-off").is_some(), "on a tab");
    click(&mut rt, "tabs-menu-new-tab");
    assert_eq!(rt.state.asked, [Asked::NewTab]);
    assert!(rt.find("tabs-menu-turn-off").is_none(), "the menu closes as one is chosen");

    // The empty strip past the tabs and their button is the strip's as well.
    let ([x, y, w, h], _) = rt.presented("tabs").expect("the strip shows");
    rt.secondary_down(x + w - 4.0, y + h / 2.0);
    rt.secondary_up(x + w - 4.0, y + h / 2.0);
    rest(&mut rt);
    assert!(rt.find("tabs-menu-turn-off").is_some(), "past the tabs");
}

#[test]
fn turning_tabs_off_from_their_menu_asks_the_host_to_show_the_setting() {
    let mut rt = window(&[Shows::List, Shows::Page], WIDE);
    let tab = format!("t-{}", rt.state.workspace.tab().id.name());
    right_click(&mut rt, &tab);
    click(&mut rt, "tabs-menu-turn-off");
    assert_eq!(rt.state.asked, [Asked::TabsSetting], "it never turns them off by itself");
    assert_eq!(rt.state.workspace.menu, None);
}

#[test]
fn the_only_tab_has_no_button_to_close_it() {
    let closes = |rt: &Runtime<Host>| {
        let labelled = |element: &rune::ElementInfo| element.label.as_deref().is_some_and(|l| l.starts_with("Close"));
        let in_strip = |element: &rune::ElementInfo| element.rect[1] < 44.0;
        rt.elements().iter().filter(|element| in_strip(element) && labelled(element)).count()
    };
    let mut rt = window(&[Shows::List, Shows::Page], WIDE);
    assert_eq!(closes(&rt), 0);
    rt.update(|host, _| {
        host.workspace.open_tab(&[], Place::default(), Place::default());
    });
    rest(&mut rt);
    assert_eq!(closes(&rt), 2);
}
