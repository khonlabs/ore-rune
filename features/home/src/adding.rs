//! What goes along with a question: the conversations open in other tabs, those read lately, and
//! the files that came with any of them or with what was already added, from a menu on the field's
//! own button. Each shows as a chip beside it, which takes it out again.

use ore_ai::{GivenFile, Source};
use ore_core::{MailStore, MessageId};
use ore_ui::surface::{self, LINE};
use ore_ui::{Scheme, format, icons, space};
use rune::{El, Icon, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Menu, MenuItem};

use crate::{HomeHost, Open};

/// The most files the menu offers.
const FILES: usize = 6;

/// What the menu offers to add, by where it is from.
struct Offered {
    tabs: Vec<MessageId>,
    recents: Vec<MessageId>,
    files: Vec<GivenFile>,
}

impl Offered {
    /// What `host` has that isn't added yet, each once.
    fn of<H: HomeHost>(host: &H) -> Self {
        let store = host.store();
        let attached = &host.home().attached;
        let is_new = |source: &Source| !attached.iter().any(|held| held.is_same(source, store));
        let mut seen: Vec<Source> = Vec::new();
        let mut fresh = |messages: Vec<MessageId>| -> Vec<MessageId> {
            let mut kept = Vec::new();
            for message in messages.into_iter().filter(|&id| store.message(id).is_some()) {
                let source = Source::Conversation(message);
                if is_new(&source) && !seen.iter().any(|other| other.is_same(&source, store)) {
                    seen.push(source);
                    kept.push(message);
                }
            }
            kept
        };
        let tabs = fresh(host.tabs());
        let recents = fresh(host.recents().to_vec());
        let held = attached.iter().filter_map(|source| match source {
            Source::Conversation(message) => Some(*message),
            _ => None,
        });
        let files = held.chain(tabs.iter().copied()).chain(recents.iter().copied());
        let files = files.flat_map(|message| files_of(store, message)).filter(|file| is_new(&file.source()));
        let files = files.take(FILES).collect();
        Self { tabs, recents, files }
    }
}

/// The files that came with the conversation of `message`, those a model can be given.
fn files_of(store: &MailStore, message: MessageId) -> Vec<GivenFile> {
    let messages = store.conversation(message).into_iter().filter_map(|id| store.message(id));
    let files = messages.flat_map(|message| {
        let part = |part: &str| Source::File { message: message.id, part: part.to_owned() };
        message.attachments.listed().iter().filter(|file| !file.inline).map(move |file| part(&file.part))
    });
    files.filter_map(|source| source.file(store)).collect()
}

/// Adds `source` to what the question is about, the keyboard back in the field.
pub(crate) fn add<H: HomeHost>(host: &mut H, source: Source) {
    let is_new = !host.home().attached.iter().any(|held| held.is_same(&source, host.store()));
    let home = host.home_mut();
    if is_new {
        home.attached.push(source);
    }
    home.open = Open::Nothing;
    home.field.focused = true;
    // Something to ask about: asking now comes first.
    crate::asking::typed(host);
}

/// The button that adds to the question, its menu in `layer`.
pub(crate) fn button<H: HomeHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let k = &scheme.kit;
    let open = host.home().open == Open::Adding;
    let trigger = Button::new("Add tabs or files")
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .icon(&icons::ADD)
        .help("Ask about a conversation or a file")
        .on_press(move |host: &mut H| host.home_mut().open = if open { Open::Nothing } else { Open::Adding })
        .build(k)
        .border(LINE, surface::hairline(k))
        .key("home-add");
    let mut menu = Menu::new("home-add-menu")
        .label("Add tabs or files")
        .trigger(trigger)
        .open(open)
        .on_close(|host: &mut H| host.home_mut().open = Open::Nothing);
    if !open {
        return menu.build(k, layer);
    }
    let Offered { tabs, recents, files } = Offered::of(host);
    let store = host.store();
    let conversation = |message: &MessageId| {
        let title = store.message(*message).map(|message| message.display_subject().to_owned()).unwrap_or_default();
        (Source::Conversation(*message), title, None)
    };
    let groups = [
        ("Open in Other Tabs", tabs.iter().map(conversation).collect::<Vec<_>>()),
        ("Read Lately", recents.iter().map(conversation).collect()),
        (
            "Files",
            files.iter().map(|file| (file.source(), file.name.clone(), Some(format::file_size(file.size)))).collect(),
        ),
    ];
    let mut at = 0;
    for (title, group) in groups.into_iter().filter(|(_, group)| !group.is_empty()) {
        menu = menu.group_label(title);
        for (source, title, detail) in group {
            let glyph = glyph(&source);
            let mut item = MenuItem::new(title).key(format!("home-add-{at}")).icon(glyph);
            if let Some(detail) = detail {
                item = item.description(detail);
            }
            menu = menu.item(item.on_select(move |host: &mut H| add(host, source.clone())));
            at += 1;
        }
    }
    if at == 0 {
        menu = menu.group_label("Conversations you open show here");
    }
    menu.build(k, layer)
}

/// What was added, a chip each.
pub(crate) fn chips<H: HomeHost>(host: &H, k: &Kit) -> Vec<El> {
    let store = host.store();
    host.home().attached.iter().enumerate().map(|(at, source)| chip::<H>(at, source, store, k)).collect()
}

fn chip<H: HomeHost>(at: usize, source: &Source, store: &MailStore, k: &Kit) -> El {
    let title = source.title(store);
    let remove = IconButton::new(&icons::CLOSE)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Mini)
        .label(format!("Remove {title}"))
        .help("Leave this out")
        .on_press(move |host: &mut H| {
            let home = host.home_mut();
            if at < home.attached.len() {
                home.attached.remove(at);
            }
            home.field.focused = true;
        })
        .build(k)
        .key(format!("home-attached-{at}-remove"));
    let height = k.text_size(24.0);
    row()
        .key(format!("home-attached-{at}"))
        .h(height)
        .max_w(CHIP)
        .min_w(0.0)
        .shrink()
        .pl(space::SM)
        .pr(space::XS / 2.0)
        .gap(space::XS)
        .center_y()
        .radius(height / 2.0)
        .fill(k.c.hover)
        .role("listitem")
        .label(title.clone())
        .child(icon(glyph(source), 12.0).color(k.c.icon_muted))
        .child(text(title).font(k.ty.small).color(k.c.text_base).truncate().shrink().min_w(0.0))
        .child(remove)
}

/// The widest a chip gets.
const CHIP: f32 = 24.0 * space::GRID;

fn glyph(source: &Source) -> &'static Icon {
    match source {
        Source::Person(_) => &icons::GUESTS,
        Source::Search(_) => &icons::SEARCH,
        Source::Conversation(_) | Source::Messages { .. } => &icons::MAIL,
        Source::File { .. } => &icons::PAPERCLIP,
    }
}
