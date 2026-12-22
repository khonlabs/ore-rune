//! The toolbar the reader puts in its pane's bar: everything done with the chosen messages, on
//! one line. Where they go and how they are marked lead it, as [`triage`] files and marks them;
//! how the open conversation reads ends it: the switch between the thread and the chat, then
//! Summarize, Translate and More (⋯). More holds what is wanted less often: marking important,
//! muting, opening up or closing every message, copying the conversation as Markdown, printing it.
//!
//! The toolbar keeps to the room the bar gives it. Where there isn't room for every tool, they
//! fold into More one at a time, in the order [`Tool::FOLDING`] gives: how the conversation reads
//! first, then the menus that file. Filing, marking and More itself never fold. A tool whose menu
//! is open never does while it is: the key that opens a folded tool's menu, `v` for Move to…,
//! brings its button back to open under, something else folding in its place.

use ore_ai::Offer;
use ore_core::chat::ConversationView;
use ore_core::{Message, MessageId};
use ore_ui::surface::{self, LINE};
use ore_ui::{Scheme, format, icons, space};
use rune::{El, Tx, el, row};
use rune_kit::{IconButton, IconButtonVariant, Kit, Loader, Menu, MenuEntry, MenuItem};

use crate::menu::{self, Submenu};
use crate::translation::Whole;
use crate::triage::Extent;
use crate::{
    Asking, ReaderHost, chosen, conversation, labeling, snoozing, summary, transcript, translation, triage, whole_rows,
};

/// The toolbar's key: the room it is laid out in is the room it has.
const ACTIONS: &str = "reader-actions";
/// A button the toolbar holds whenever anything is chosen, as wide as each of its buttons.
const MEASURE: &str = "reader-read";
/// How many marking buttons the toolbar always holds: read or unread, and flagged.
const MARKS: usize = 2;
/// How far a width laid out may miss the sum of its parts.
const ROUNDING: f32 = 0.5;

/// A tool the toolbar holds while it has room for it, and folds into More while it hasn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    /// The switch between the thread and the chat.
    View,
    Translate,
    Summarize,
    LabelAs,
    MoveTo,
    Snooze,
}

impl Tool {
    /// The order the tools fold in as the room runs short: how the conversation reads before
    /// where its mail goes, and the menu wanted least first.
    pub(crate) const FOLDING: [Tool; 6] =
        [Tool::View, Tool::Translate, Tool::Summarize, Tool::LabelAs, Tool::MoveTo, Tool::Snooze];

    /// The submenu of More it shows as, once folded: none for those that act at once.
    fn submenu(self) -> Option<Submenu> {
        match self {
            Tool::MoveTo => Some(Submenu::MoveTo),
            Tool::LabelAs => Some(Submenu::LabelAs),
            Tool::Snooze => Some(Submenu::Snooze),
            Tool::View | Tool::Translate | Tool::Summarize => None,
        }
    }
}

/// What the toolbar offers for the chosen messages, before any of it folds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Offered {
    /// How many filing buttons lead it: the way in or back, Junk, Trash, out for good.
    pub(crate) filing: usize,
    pub(crate) move_to: bool,
    pub(crate) label_as: bool,
    pub(crate) snooze: bool,
    /// One conversation is open: the switch between how it reads is offered.
    pub(crate) view: bool,
    pub(crate) summarize: bool,
    pub(crate) translate: bool,
    /// More has items of its own, whether anything folds into it or not.
    pub(crate) more: bool,
}

impl Offered {
    fn has(&self, tool: Tool) -> bool {
        match tool {
            Tool::View => self.view,
            Tool::Translate => self.translate,
            Tool::Summarize => self.summarize,
            Tool::LabelAs => self.label_as,
            Tool::MoveTo => self.move_to,
            Tool::Snooze => self.snooze,
        }
    }

    /// Whether More shows with `folded` in it.
    fn shows_more(&self, folded: &[Tool]) -> bool {
        self.more || !folded.is_empty()
    }

    /// How wide the toolbar stands with `folded` in More, each of its buttons `tool` points
    /// across: its groups, each on a cluster of its own, [`space::SM`] apart, and the room
    /// between the two ends.
    pub(crate) fn width(&self, folded: &[Tool], tool: f32) -> f32 {
        let shown = |tools: &[Tool]| tools.iter().filter(|&&t| self.has(t) && !folded.contains(&t)).count();
        let filing = cluster(self.filing + shown(&[Tool::MoveTo, Tool::LabelAs]), tool);
        let marking = cluster(MARKS + shown(&[Tool::Snooze]), tool);
        let reading = shown(&[Tool::Summarize, Tool::Translate]) + usize::from(self.shows_more(folded));
        let trailing: Vec<f32> =
            [(shown(&[Tool::View]) > 0).then(|| cluster(2, tool)), (reading > 0).then(|| cluster(reading, tool))]
                .into_iter()
                .flatten()
                .collect();
        let leading = filing + space::SM + marking;
        match trailing.is_empty() {
            true => leading,
            // The room between the ends is a child of the row too: one gap more.
            false => leading + space::SM + trailing.iter().map(|width| space::SM + width).sum::<f32>(),
        }
    }
}

/// How wide a cluster of `buttons`, each `tool` points across, stands ([`surface::cluster`]).
fn cluster(buttons: usize, tool: f32) -> f32 {
    let n = buttons as f32;
    n * tool + (n - 1.0).max(0.0) * space::XS + 2.0 * space::XS + 2.0 * LINE
}

/// The tools of `offered` that fold into More for the toolbar to fit in `room` points, its buttons
/// `tool` points across, in the order they fold; `kept`, the one whose menu is open, never does.
pub(crate) fn folding(offered: &Offered, tool: f32, room: f32, kept: Option<Tool>) -> Vec<Tool> {
    let mut folded = Vec::new();
    for candidate in Tool::FOLDING {
        if offered.width(&folded, tool) <= room + ROUNDING {
            break;
        }
        if offered.has(candidate) && Some(candidate) != kept {
            folded.push(candidate);
        }
    }
    folded
}

/// What the toolbar offers for `chosen`, the chosen messages, whose rows show `rows` whole.
fn offered<H: ReaderHost>(host: &H, chosen: &[&Message], rows: &[Vec<&Message>]) -> Offered {
    let store = host.store();
    let discarded = triage::discarded(store, chosen);
    let open = open(host);
    let assistant = host.assistant().offer() != Offer::Off;
    let marks = triage::importance(store, &rows.concat()).is_some() || triage::muting(store, chosen).is_some();
    Offered {
        filing: triage::filing(discarded).len(),
        move_to: !store.move_targets(chosen, rows, format::now()).is_empty(),
        label_as: !store.labels_for(rows).is_empty(),
        snooze: discarded.is_none(),
        view: open.is_some(),
        summarize: open.is_some() && assistant,
        translate: open.is_some_and(|open| assistant && translation::whole(host, open) != Whole::Nothing),
        // An open conversation is copied and printed from it.
        more: open.is_some() || marks,
    }
}

/// The message open in the reader, while one is and is still in the store.
fn open<H: ReaderHost>(host: &H) -> Option<MessageId> {
    host.selection().open().filter(|&open| host.store().message(open).is_some())
}

/// The tools folded into More as the toolbar was last laid out: none before it first is.
pub(crate) fn folded<H: ReaderHost>(host: &H) -> Vec<Tool> {
    let chosen = chosen(host);
    folded_for(host, &offered(host, &chosen, &whole_rows(host, &chosen)))
}

fn folded_for<H: ReaderHost>(host: &H, offered: &Offered) -> Vec<Tool> {
    let width = |rect: [f32; 4]| rect[2];
    let (Some(room), Some(tool)) = (rune::memo::layout_with(ACTIONS, width), rune::memo::layout_with(MEASURE, width))
    else {
        return Vec::new();
    };
    folding(offered, tool, room, kept(host))
}

/// The tool whose menu is open, which stays on the toolbar while it is: opened by its key while it
/// was folded, its button comes back for it to open under.
fn kept<H: ReaderHost>(host: &H) -> Option<Tool> {
    match host.reader().asking {
        Some(Asking::MoveTo) => Some(Tool::MoveTo),
        Some(Asking::LabelAs) => Some(Tool::LabelAs),
        Some(Asking::Snooze) => Some(Tool::Snooze),
        _ => None,
    }
}

/// The toolbar for the chosen messages, nothing while none is: where they go, how they are
/// marked, then how the open conversation reads, each kind on a cluster of its own. Writing from
/// the open message is the bar's, over the foot of its conversation ([`crate::answer::foot`]).
pub fn actions<H: ReaderHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let chosen = chosen(host);
    if chosen.is_empty() {
        return row();
    }
    let rows = whole_rows(host, &chosen);
    let offered = offered(host, &chosen, &rows);
    let folded = folded_for(host, &offered);
    let shows = |tool: Tool| offered.has(tool) && !folded.contains(&tool);
    let single_keys = host.single_keys();
    let store = host.store();

    let mut filing = row().gap(space::XS).center_y();
    for &filed in triage::filing(triage::discarded(store, &chosen)) {
        filing = filing.child(triage::button::<H>(filed, single_keys, k));
    }
    if shows(Tool::MoveTo) {
        filing = filing.children(triage::move_menu(host, &chosen, &rows, k).map(|menu| menu.build_trigger(k)));
    }
    if shows(Tool::LabelAs) {
        filing = filing.children(labeling::menu(host, &chosen, &rows, k).map(|menu| menu.build_trigger(k)));
    }
    let mut marking = row().gap(space::XS).center_y();
    for marked in triage::marking(&rows) {
        marking = marking.child(triage::button::<H>(marked, single_keys, k));
    }
    if shows(Tool::Snooze) {
        marking = marking.children(snoozing::menu(host, &chosen, k).map(|menu| menu.build_trigger(k)));
    }

    let mut trailing = Vec::new();
    if shows(Tool::View) {
        trailing.push(surface::cluster(k, view_switch::<H>(host, k)));
    }
    let mut reading = row().gap(space::XS).center_y();
    if let Some(open) = open(host) {
        if shows(Tool::Summarize) {
            reading = reading.children(summary::button(host, k));
        }
        if shows(Tool::Translate) {
            reading = reading.children(translation::conversation_button(host, open, k));
        }
    }
    let reads = shows(Tool::Summarize) || shows(Tool::Translate);
    if offered.shows_more(&folded) {
        let ids: Vec<MessageId> = chosen.iter().map(|m| m.id).collect();
        reading = reading.child(more_button::<H>(host, ids, k));
    }
    if reads || offered.shows_more(&folded) {
        trailing.push(surface::cluster(k, reading));
    }

    let mut toolbar = row()
        .key(ACTIONS)
        .w_full()
        .min_w(0.0)
        .gap(space::SM)
        .center_y()
        .role("toolbar")
        .label("Message")
        .child(surface::cluster(k, filing))
        .child(surface::cluster(k, marking));
    if !trailing.is_empty() {
        toolbar = toolbar.child(el().grow(1.0).min_w(0.0).a11y_hidden()).children(trailing);
    }
    toolbar
}

/// The switch between reading the conversation as a thread and as a chat: a button for each,
/// the one it reads as pressed.
fn view_switch<H: ReaderHost>(host: &H, k: &Kit) -> El {
    let reads_as = host.conversation_view();
    let mut switch = row().key("reader-view").gap(space::XS).center_y().label("Conversation view");
    for view in ConversationView::ALL {
        let (glyph, help) = view_look(view);
        let button = IconButton::new(glyph)
            .variant(IconButtonVariant::GhostMuted)
            .pressed(view == reads_as)
            .label(format!("Read as {}", view.title()))
            .help(help)
            .on_press(move |host: &mut H| host.choose_conversation_view(view))
            .build(k)
            .key(format!("reader-view-{}", view.name()));
        switch = switch.child(button);
    }
    switch
}

/// How `view`'s button looks, and what its tooltip says.
fn view_look(view: ConversationView) -> (&'static rune::Icon, &'static str) {
    match view {
        ConversationView::Thread => (&icons::THREAD, "Each message in full, one after another"),
        ConversationView::Chat => (&icons::CHAT, "What each message says, as a chat"),
    }
}

/// More (⋯), on `messages`, the chosen ones, which opens its menu under it: a loader in its
/// place while the open conversation is being gathered to copy or print.
fn more_button<H: ReaderHost>(host: &H, messages: Vec<MessageId>, k: &Kit) -> El {
    let gathering = open(host).is_some_and(|open| transcript::gathering(host, open));
    more_menu::<H>(messages, gathering, menu::toolbar_open(host), k).build_trigger(k)
}

/// The menu under More, `open` or not, without its items.
fn more_menu<H: ReaderHost>(messages: Vec<MessageId>, gathering: bool, open: bool, k: &Kit) -> Menu {
    let glyph = match gathering {
        true => IconButton::from_el(Loader::new().size(space::MD).color(k.c.icon_muted).build(k)),
        false => IconButton::new(&icons::ELLIPSIS),
    };
    let trigger =
        glyph.variant(IconButtonVariant::GhostMuted).label("More").help("More").on_press(move |host: &mut H| {
            host.reader_mut().asking = Some(menu::on_toolbar(messages.clone()));
        });
    Menu::new("reader-more-menu").label("More").trigger(trigger.build(k).key("reader-more")).open(open)
}

/// More's menu, open, on `messages`, the chosen ones, with `submenu` open, as [`menu::overlay`]
/// lays it over the window under its button: the tools folded into it, as the toolbar orders
/// them; then the marks the toolbar has no button for; then, for the open conversation, how it
/// reads and what is done with the whole of it.
pub(crate) fn more_overlay<H: ReaderHost>(
    host: &H,
    messages: &[&Message],
    submenu: Option<Submenu>,
    k: &Kit,
    layer: &mut Vec<El>,
) {
    let store = host.store();
    let rows = whole_rows(host, messages);
    let ids: Vec<MessageId> = messages.iter().map(|m| m.id).collect();
    let folded = folded(host);
    let single_keys = host.single_keys();
    let unfolded = |tool: Tool| !folded.contains(&tool);

    let mut filing = Vec::new();
    for tool in [Tool::MoveTo, Tool::LabelAs, Tool::Snooze].into_iter().filter(|&tool| !unfolded(tool)) {
        let (entries, item) = match tool {
            Tool::MoveTo => {
                let targets = store.move_targets(messages, &rows, format::now());
                (
                    triage::move_items::<H>(&targets, &ids, Extent::Rows, "more-move-to", k),
                    MenuItem::new("Move to").key("reader-more-move").icon(&icons::FOLDER),
                )
            }
            Tool::LabelAs => (
                labeling::items::<H>(&store.labels_for(&rows), &ids, Extent::Rows, "more-label-as", k),
                MenuItem::new("Label as").key("reader-more-label").icon(&icons::LABEL),
            ),
            _ => (
                snoozing::items::<H>(&ids, Extent::Rows, "more-snooze"),
                MenuItem::new("Snooze").key("reader-more-snooze").icon(&icons::CLOCK),
            ),
        };
        if let (false, Some(which)) = (entries.is_empty(), tool.submenu()) {
            let entries = entries.into_iter().map(MenuEntry::item).collect();
            filing.push(menu::submenu::<H>(item, which, entries, submenu));
        }
    }
    let mut marks = Vec::new();
    if let Some(importance) = triage::importance(store, &rows.concat()) {
        marks.push(menu::item::<H>(importance, &ids, Extent::Rows, single_keys));
    }
    if let Some(mute) = triage::muting(store, messages) {
        marks.push(menu::item::<H>(mute, &ids, Extent::Rows, single_keys));
    }
    let mut sections = vec![filing, marks];
    if let Some(open) = open(host) {
        sections.push(reading::<H>(host, open, &folded));
        sections.push(whole::<H>(host, single_keys));
    }

    let mut menu = more_menu::<H>(ids, false, true, k).on_close(triage::dismiss::<H>);
    for (at, section) in sections.into_iter().filter(|section| !section.is_empty()).enumerate() {
        if at > 0 {
            menu = menu.separator();
        }
        menu = section.into_iter().fold(menu, Menu::item);
    }
    menu.build_overlay(k, layer);
}

/// What More's menu holds of how the conversation of `open` reads: the tools of the kind folded
/// into it.
fn reading<H: ReaderHost>(host: &H, open: MessageId, folded: &[Tool]) -> Vec<MenuItem> {
    let mut items = Vec::new();
    if folded.contains(&Tool::Summarize) {
        items.push(MenuItem::new("Summarize").key("reader-more-summarize").icon(&icons::SPARKLES).on_select(
            |host: &mut H| {
                triage::dismiss(host);
                summary::ask_or_set_up(host);
            },
        ));
    }
    if folded.contains(&Tool::Translate) && translation::whole(host, open) != Whole::Nothing {
        let (title, enabled) = translation::offer(host);
        let item = MenuItem::new(title).key("reader-more-translate").icon(&icons::GLOBE).aria_disabled(!enabled);
        items.push(item.on_select(|host: &mut H| {
            triage::dismiss(host);
            translation::translate_conversation(host);
        }));
    }
    if folded.contains(&Tool::View) {
        let reads_as = host.conversation_view();
        for view in ConversationView::ALL {
            let item = MenuItem::new(format!("Read as {}", view.title()))
                .key(format!("reader-more-view-{}", view.name()))
                .icon(view_look(view).0)
                .radio(view == reads_as);
            items.push(item.on_select(move |host: &mut H| {
                triage::dismiss(host);
                host.choose_conversation_view(view);
            }));
        }
    }
    items
}

/// What More's menu holds for the open conversation whole: opening up or closing every message
/// of a thread, copying it as Markdown, printing it all.
fn whole<H: ReaderHost>(host: &H, single_keys: bool) -> Vec<MenuItem> {
    let mut items = Vec::new();
    let opens = !conversation::turning(host, true).is_empty();
    if opens || !conversation::turning(host, false).is_empty() {
        let (title, keys) = conversation::fold_all(opens);
        let glyph = if opens { &icons::UNFOLD } else { &icons::FOLD };
        let key = if opens { "reader-expand-all" } else { "reader-collapse-all" };
        let item = MenuItem::new(title).key(key).icon(glyph).on_select(move |host: &mut H| {
            triage::dismiss(host);
            conversation::expand_all(host, opens);
        });
        items.push(match keys.hint(single_keys) {
            Some(hint) => item.shortcut(hint),
            None => item,
        });
    }
    items.push(MenuItem::new("Copy as Markdown").key("reader-copy-markdown").icon(&icons::DUPLICATE).on_select_tx(
        |host: &mut H, tx: &mut Tx| {
            triage::dismiss(host);
            transcript::copy_as_markdown(host, tx);
        },
    ));
    let print =
        MenuItem::new("Print All").key("reader-print").icon(&icons::PRINT).on_select_tx(|host: &mut H, tx: &mut Tx| {
            triage::dismiss(host);
            transcript::print_all(host, tx);
        });
    items.push(match conversation::PRINT.hint(single_keys) {
        Some(hint) => print.shortcut(hint),
        None => print,
    });
    items
}

#[cfg(test)]
pub(crate) mod tests;
