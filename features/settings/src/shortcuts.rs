//! Shortcuts: whether single keys act, then every key that works, in the groups the host lists
//! them in. Each line names what its keys do beside the single key, while there is one, and the
//! chord; single keys show dimmed while they are off.

use ore_ui::keys::{Shortcut, single_chord};
use ore_ui::space;
use rune::{Chord, El, KeyPlatform, col, row, text};
use rune_kit::{Keybind, KeybindVariant, Kit, Switch};

use crate::{Choice, SettingsHost};
use ore_ui::settings::{section, setting};

pub(crate) fn view<H: SettingsHost>(host: &H, k: &Kit) -> El {
    let single_keys = host.choices().single_keys;
    let groups = host.shortcuts().into_iter().map(|group| {
        let lines = group.shortcuts.iter().map(|shortcut| line(group.title, shortcut, single_keys, k)).collect();
        section(k, group.title, lines)
    });
    col()
        .w_full()
        .gap(space::LG)
        .child(section(k, "Keyboard", vec![single_keys_switch::<H>(single_keys, k)]))
        .children(groups)
}

fn single_keys_switch<H: SettingsHost>(on: bool, k: &Kit) -> El {
    let control = Switch::new(on)
        .label("Single-key shortcuts")
        .hide_label()
        .on_toggle(move |host: &mut H| host.make_choice(Choice::SingleKeys(!on)))
        .build(k)
        .key("settings-single-keys");
    let detail = "Type one key to act, as in Gmail: E archives, R replies. Off, the dimmed keys below do nothing; \
                  the rest still work.";
    setting(k, "Single-key shortcuts", detail, control)
}

/// What `shortcut` does, beside its single key (after its lead, when it has one: G then I), dimmed
/// while single keys are off, and its chord; keyed by its group's title as well, as two groups may
/// each name a key alike (Actual Size).
fn line(group: &str, shortcut: &Shortcut, single_keys: bool, k: &Kit) -> El {
    let key = format!("settings-shortcut-{group}-{}", shortcut.does);
    let mut keys = row().gap(space::SM).center_y();
    if let Some(lead) = shortcut.keys.lead {
        keys = keys
            .child(single_caps(lead, single_keys, k).key(format!("{key}-lead")))
            .child(text("then").font(k.ty.caption()).color(k.c.text_faint));
    }
    if let Some(single) = shortcut.keys.single {
        keys = keys.child(single_caps(single, single_keys, k).key(format!("{key}-single")));
    }
    if let Some(&chord) = shortcut.keys.chords.first() {
        if shortcut.keys.single.is_some() {
            keys = keys.child(text("or").font(k.ty.caption()).color(k.c.text_faint));
        }
        keys = keys.child(caps(chord, KeybindVariant::Neutral, k).key(format!("{key}-chord")));
    }
    row()
        .key(key)
        .w_full()
        .gap(space::MD)
        .px(space::MD)
        .py(space::SM)
        .center_y()
        .child(text(shortcut.does).font(k.ty.ui).color(k.c.text_base).grow(1.0).min_w(0.0))
        .child(keys)
}

/// `key`'s keycaps; while single keys are off, dimmed and named as off.
fn single_caps(key: char, single_keys: bool, k: &Kit) -> El {
    let chord = single_chord(key);
    if single_keys {
        return caps(chord, KeybindVariant::Neutral, k);
    }
    let named = format!("{}, turned off", keycaps(chord).join(" "));
    caps(chord, KeybindVariant::Ghost, k).label(named)
}

fn caps(chord: Chord, variant: KeybindVariant, k: &Kit) -> El {
    Keybind::new(&keycaps(chord)).variant(variant).build(k)
}

/// The keys of `chord` as this platform names them: ⇧⌘R on a Mac, Ctrl Shift R elsewhere.
fn keycaps(chord: Chord) -> Vec<String> {
    chord.keycaps_on(KeyPlatform::current())
}
