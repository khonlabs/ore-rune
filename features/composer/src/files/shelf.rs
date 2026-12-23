//! The files of a composer as it shows them, between the message and its actions: a tile for each, with its
//! kind, its name and its size, which opens it when pressed, and an × that takes it off. One on its way has
//! a loader where its kind will be. However many there are, the message and its actions stay where they are:
//! past two rows and a half, the half showing there is more, the tiles scroll in a place of their own. Over
//! them one line says how many there are and what they come to, and when that is more than the account they
//! go from takes.
//!
//! A tile is known by its place on the shelf: a file that has come fills in the tile it was on its way in,
//! and those behind one taken off each move up a tile.

use ore_core::{LimitSetBy, OutgoingAttachment, file_risk};
use ore_ui::{Scheme, format, icons, space, surface, widgets};
use rune::{El, ScrollSpec, Transition, Tx, col, el, icon, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, Loader};

use super::opening::open;
use super::{FileBatch, forget, hand_on, remove, stop};
use crate::ComposerHost;
use crate::answering::{self, Carrying};
use crate::dock::{Composer, ComposerId, Stage};

/// The narrowest a tile is where there is room for more than one side by side. They share the shelf's width
/// from one margin to the other: two in the corner and under a conversation, more in a composer that fills
/// the window.
const LEAST_WIDTH: f32 = 26.0 * space::GRID;
/// How tall a tile is.
const TILE_HEIGHT: f32 = 6.0 * space::GRID;
/// How large its kind is shown.
const KIND: f32 = 4.0 * space::GRID;
/// The room it keeps at its end for the button that takes its file off.
const BUTTON_ROOM: f32 = 5.0 * space::GRID;
/// The room round the tiles within what they scroll in, for the ring round the one with the keys' focus.
const RING: f32 = space::XS;
/// How tall the tiles show at the most: two rows, and half of the next.
const MOST_SHOWN: f32 = RING + 2.5 * TILE_HEIGHT + 2.0 * space::SM;
/// How tall they show at the least, where the composer is too short for more: one row.
const LEAST_SHOWN: f32 = TILE_HEIGHT + 2.0 * RING;

/// Seconds a file is on its way before a loader says so.
const WAIT_SHOWS_AFTER: f32 = 0.5;

/// Composer `id`'s files, those attached and those on their way; nothing while it has none, and what it
/// carries is within what its account takes.
pub(crate) fn view<H: ComposerHost>(host: &H, id: ComposerId, scheme: &Scheme) -> Option<El> {
    let k = &scheme.kit;
    let composer = host.dock().composer(id)?;
    let mut tiles: Vec<El> = Vec::new();
    match &composer.stage {
        Stage::Preparing(preparing) => tiles.extend(preparing.given.iter().enumerate().map(|(index, given)| {
            coming(k, id, index, &given.name(), move |host: &mut H, tx: &mut Tx| forget(host, id, index, tx))
        })),
        Stage::Writing(writing) => {
            tiles.extend(
                writing.draft.files.iter().enumerate().map(|(place, file)| attached::<H>(scheme, id, place, file)),
            );
            if composer.carrying == Carrying::Asked {
                tiles.push(coming(
                    k,
                    id,
                    tiles.len(),
                    "Original message’s files",
                    move |host: &mut H, tx: &mut Tx| {
                        answering::carry_none(host, id);
                        hand_on(host, id, tx);
                    },
                ));
            }
            for (attempt, index, name) in writing.coming.files() {
                let batch = FileBatch { composer: id, attempt };
                tiles.push(coming(k, id, tiles.len(), name, move |host: &mut H, tx: &mut Tx| {
                    stop(host, batch, index, tx);
                }));
            }
        }
    }
    let said = summary(host, &composer.stage);
    if tiles.is_empty() && said.is_none() {
        return None;
    }
    let rule = el().w_full().h(surface::LINE).fill(k.c.border_muted);
    let shelf = col().key(id.key("files")).w_full().shrink().child(rule);
    let shelf = shelf.children(said.map(|said| line(id, said, k)));
    if tiles.is_empty() {
        return Some(shelf);
    }
    let tiles = el().w_full().auto_fill_columns(LEAST_WIDTH).gap(space::SM).children(tiles);
    let scrolls = col()
        .key(id.key("files-shown"))
        .w_full()
        .shrink()
        .min_h(LEAST_SHOWN)
        .max_h(MOST_SHOWN)
        .px(space::MD)
        .py(RING)
        .scroll(ScrollSpec::default())
        .child(tiles);
    // What is left of the space between two things, past the room for the ring.
    let place = el().key(id.key("files-place")).w_full().py(space::SM - RING).shrink().child(scrolls);
    Some(shelf.child(place))
}

/// How many tiles `composer` shows.
pub(super) fn tiles(composer: &Composer) -> usize {
    match &composer.stage {
        Stage::Preparing(preparing) => preparing.given.len(),
        Stage::Writing(writing) => {
            let carried = usize::from(composer.carrying == Carrying::Asked);
            writing.draft.files.len() + carried + writing.coming.files().count()
        }
    }
}

/// The key of the tile at `place` on composer `id`'s shelf, as far as it is the file: what the person presses
/// to open it.
fn opens(id: ComposerId, place: usize) -> String {
    id.key(&format!("file-{place}"))
}

/// The key of the button that takes off composer `id` what is at `place` on its shelf.
pub(super) fn removes(id: ComposerId, place: usize) -> String {
    id.key(&format!("file-{place}-remove"))
}

/// `file`, attached, at `place` on composer `id`'s shelf: what it is, which opens it, and over its end the
/// button that takes it off. The two stand beside each other for the keys and for assistive technology.
fn attached<H: ComposerHost>(scheme: &Scheme, id: ComposerId, place: usize, file: &OutgoingAttachment) -> El {
    let k = &scheme.kit;
    let name = &file.name;
    let size = format::file_size(file.data.len() as u64);
    let (opened, removed) = (file.data.clone(), file.data.clone());
    let kind = widgets::file_tile(scheme, file_risk::extension(name).as_deref(), KIND).key("kind");
    let what = what(k, kind, name, &size)
        .role("button")
        .focusable(true)
        // As a file does in the system's own lists.
        .press_on_return()
        .label(format!("Open {name}, {size}"))
        .on_press(move |host: &mut H, tx: &mut Tx| open(host, id, &opened, tx));
    let takes_off = IconButton::new(k.glyph.close)
        .label(format!("Remove {name}"))
        .help("Remove Attachment")
        .on_press(move |host: &mut H, tx: &mut Tx| remove(host, id, &removed, tx));
    tile(k, id, place, k.interactive(what), takes_off)
}

/// A file called `name` that is on its way, in the tile it will have, at `place` on composer `id`'s shelf:
/// `let_go` waits for it no longer. It scrolls into view as it is added, among the many there may be.
fn coming<H: ComposerHost>(
    k: &Kit,
    id: ComposerId,
    place: usize,
    name: &str,
    let_go: impl Fn(&mut H, &mut Tx) + 'static,
) -> El {
    // What is on this computer is here sooner than a loader would be seen.
    let loader = el().size(KIND, KIND).center().child(Loader::new().size(space::MD).build(k));
    let what = what(k, loader.key("loader").enter_delay(WAIT_SHOWS_AFTER), name, "Attaching…");
    let what = what.role("group").label(format!("Attaching {name}"));
    let lets_go =
        IconButton::new(k.glyph.close).label(format!("Stop Attaching {name}")).help("Stop Attaching").on_press(let_go);
    tile(k, id, place, what, lets_go)
        .on_mount(move |_: &mut H, tx: &mut Tx| tx.scroll_into_view(opens(id, place).as_str()))
}

/// What a tile says of a file: its `kind`, which fades in over the loader it had while it was on its way,
/// then its name over `detail`. The name is cut in its middle where
/// it is too long, so its extension stays, and is whole in its tooltip then.
fn what(k: &Kit, kind: El, name: &str, detail: &str) -> El {
    let name = text(name.to_owned())
        .font(k.ty.small_medium)
        .color(k.c.text_base)
        .truncate_middle()
        .help_when_truncated(name.to_owned());
    let lines = col()
        .grow(1.0)
        .min_w(0.0)
        .child(name)
        .child(text(detail.to_owned()).font(k.ty.small).color(k.c.text_muted).truncate());
    row()
        .w_full()
        .h_full()
        .gap(space::SM)
        .center_y()
        .pl(space::SM)
        // Clear of the button at its end.
        .pr(BUTTON_ROOM)
        .radius(k.radius.md)
        .continuous_corners()
        .child(el().size(KIND, KIND).child(kind.absolute(0.0, 0.0).transition(Transition::opacity())))
        .child(lines)
}

/// The tile at `place` on composer `id`'s shelf: `what` is there, and `takes_off`, which takes it off the
/// message.
fn tile(k: &Kit, id: ComposerId, place: usize, what: El, takes_off: IconButton) -> El {
    let takes_off = takes_off.variant(IconButtonVariant::GhostMuted).control_size(ControlSize::Small).build(k);
    let at_its_end = row().pin(None, Some(0.0), Some(space::SM), Some(0.0)).center_y();
    el().key(id.key(&format!("file-{place}-tile")))
        .h(TILE_HEIGHT)
        .min_w(0.0)
        .radius(k.radius.md)
        .continuous_corners()
        .border(surface::LINE, surface::hairline(k))
        .child(what.key(opens(id, place)))
        .child(at_its_end.child(takes_off.key(removes(id, place))))
}

/// What the line over the tiles says.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Summary {
    says: String,
    /// The account it goes from may not take it: the line warns.
    past: bool,
}

/// How many files and pictures there are in a composer at `stage`, those on their way with them, and what they
/// come to so far, where that isn't said by the one tile there is; or by how much it is past what the account
/// it goes from takes.
fn summary<H: ComposerHost>(host: &H, stage: &Stage) -> Option<Summary> {
    let (files, pictures, size, limit) = match stage {
        Stage::Preparing(preparing) => (preparing.given.iter().filter(|given| given.attaches()).count(), 0, 0, None),
        Stage::Writing(writing) => {
            let draft = &writing.draft;
            let account = host.store().account(draft.account);
            let limit = account.and_then(|account| Some((account.provider.name(), draft.past_limit(account)?)));
            (draft.files.len() + writing.coming.to_attach(), draft.pictures_set(), draft.files_size(), limit)
        }
    };
    if files < 2 && limit.is_none() {
        return None;
    }
    let count = |count: usize, one: &str| match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        _ => Some(format!("{count} {one}s")),
    };
    let what = match (count(files, "file"), count(pictures, "picture")) {
        (Some(files), Some(pictures)) => format!("{files} and {pictures}"),
        (Some(one), None) | (None, Some(one)) => one,
        // It is what the message it encloses shows.
        (None, None) => "Quoted pictures".to_owned(),
    };
    let comes_to = format::file_size(size);
    let says = match limit {
        None if size == 0 => what,
        None => format!("{what} · {comes_to}"),
        Some((service, limit)) => {
            let takes = match limit.set_by {
                LimitSetBy::Service => "takes",
                LimitSetBy::Administrator => "usually takes",
            };
            format!("{what} · {comes_to}, more than the {} {service} {takes}", format::file_size(limit.files))
        }
    };
    Some(Summary { says, past: limit.is_some() })
}

/// Seconds the line over the tiles waits before it fades in: they have made room for it by then.
const LINE_COMES_AFTER: f32 = 0.15;

/// `summary` as a line, a warning sign before it where it warns.
fn line(id: ComposerId, summary: Summary, k: &Kit) -> El {
    let c = &k.c;
    let ink = if summary.past { c.text_base } else { c.text_muted };
    let sign = summary.past.then(|| icon(&icons::WARNING, space::MD).color(c.warning.icon));
    row()
        .key(id.key("files-summary"))
        .enter_delay(LINE_COMES_AFTER)
        .w_full()
        .px(space::MD)
        .pt(space::SM)
        .gap(space::XS)
        .center_y()
        .children(sign)
        .child(text(summary.says).font(k.ty.small).color(ink).wrap().shrink())
}

#[cfg(test)]
mod tests;
