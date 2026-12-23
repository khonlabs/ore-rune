//! Files held over a composer, and let go on it. Anywhere on it they attach; on its message, pictures are
//! set among the words, as in Gmail. The whole composer says which while they are held over it, so the
//! person knows before they let go. It comes to the front as it takes them: what comes of them is said
//! there, and a composer behind another couldn't.

use std::path::PathBuf;

use ore_core::filename;
use ore_ui::{icons, widgets};
use rune::{El, Tx};
use rune_kit::Kit;

use crate::ComposerHost;
use crate::dock::ComposerId;
use crate::files::{self, Place};

/// Where files held over a composer would go, let go there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Held {
    /// None are held over it.
    #[default]
    Elsewhere,
    /// All of them there.
    Over(Place),
}

/// How files are moved over a composer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    /// They came over it, or over its message on the way.
    Entered,
    /// They came over its message, all of them pictures or not.
    OverMessage { pictures: bool },
    /// They left its message.
    OffMessage,
    /// They left it, or were let go.
    Left,
}

/// Moves `held` on by `event`. The message and the composer around it each hear of them coming and
/// going, in no order to rely on.
fn step(held: &mut Held, event: Event) {
    *held = match (*held, event) {
        (_, Event::Left) => Held::Elsewhere,
        (_, Event::OverMessage { pictures: true }) => Held::Over(Place::Text),
        (_, Event::OverMessage { pictures: false }) | (Held::Elsewhere, Event::Entered) => Held::Over(Place::Files),
        (Held::Over(_), Event::OffMessage) => Held::Over(Place::Files),
        (Held::Over(place), Event::Entered) => Held::Over(place),
        (Held::Elsewhere, Event::OffMessage) => Held::Elsewhere,
    };
}

/// `frame`, all of composer `id`, minimized or not: files let go on it attach, and while they are `held`
/// over it, it says what letting go does.
pub(crate) fn frame<H: ComposerHost>(frame: El, id: ComposerId, held: Held, k: &Kit) -> El {
    let frame =
        frame.on_drop_files(move |host: &mut H, paths: &[PathBuf], _: &mut Tx| let_go(host, id, paths, Place::Files));
    let frame = frame.on_drop_hover_within(move |host: &mut H, over: bool, _: &mut Tx| {
        moved(host, id, if over { Event::Entered } else { Event::Left });
    });
    match held {
        Held::Elsewhere => frame,
        Held::Over(Place::Files) => frame.child(widgets::drop_target(k, &icons::PAPERCLIP, "Drop to Attach")),
        Held::Over(Place::Text) => frame.child(widgets::drop_target(k, &icons::INSERT_PHOTO, "Drop to Insert")),
    }
}

/// `message`, where composer `id`'s words are: of the files let go on it, pictures are set among them.
pub(crate) fn message<H: ComposerHost>(message: El, id: ComposerId) -> El {
    message
        .on_drop_files(move |host: &mut H, paths: &[PathBuf], _: &mut Tx| let_go(host, id, paths, Place::Text))
        .on_drop_hover(move |host: &mut H, over: bool, tx: &mut Tx| {
            let pictures = tx
                .drag_paths()
                .is_some_and(|paths| paths.iter().all(|path| !Place::Text.attaches(&filename::of_path(path))));
            moved(host, id, if over { Event::OverMessage { pictures } } else { Event::OffMessage });
        })
}

fn moved<H: ComposerHost>(host: &mut H, id: ComposerId, event: Event) {
    if let Some(composer) = host.dock_mut().composer_mut(id) {
        step(&mut composer.held, event);
    }
}

/// The files at `paths` were let go on composer `id`, to go where `into` says.
fn let_go<H: ComposerHost>(host: &mut H, id: ComposerId, paths: &[PathBuf], into: Place) {
    host.dock_mut().bring_forward(id);
    files::expect(host, id, paths.to_vec(), into);
}

#[cfg(test)]
mod tests;
