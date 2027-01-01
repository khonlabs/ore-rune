//! Shortcuts: whether single keys act, then every key that works, in the groups the host lists
//! them in. Each line names what its keys do beside the single key, while there is one, and the
//! chords; single keys show dimmed while they are off. Pressing a line changes its keys
//! ([`Changing`]): it opens on a field that takes the next key pressed, over what there is to say of
//! it and the ways to give back the keys the shortcut comes with, or to leave it none.

mod changing;

use ore_ui::keys::{Keys, Reads, Shortcut, ShortcutGroup, is_bare, single_chord};
use ore_ui::settings::{Setting, section, setting};
use ore_ui::space;
use ore_ui::widgets::{Answer, Confirm, dialog_text, dialog_title};
use rune::{Chord, El, Key, KeyEvent, KeyPlatform, Transition, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Keybind, KeybindVariant, Kit};

use crate::{Choice, SettingsHost};
use changing::{Board, Effect, Event, Heard, Refusal, Taking, Typed};

pub(crate) use changing::Changing;

/// The field that takes a shortcut's new keys, while one waits for them.
const RECORDER: &str = "settings-shortcut-recorder";

pub(crate) fn view<H: SettingsHost>(host: &H, k: &Kit) -> El {
    let single_keys = host.choices().single_keys;
    let groups = host.shortcuts();
    let changing = host.settings().changing();
    let lists = groups.iter().map(|group| {
        let lines = group.shortcuts.iter().map(|shortcut| match changing {
            Changing::Recording { name, heard } if *name == shortcut.name => {
                recording::<H>(shortcut, *heard, single_keys, k)
            }
            _ => line::<H>(shortcut, single_keys, k),
        });
        section(k, group.title, lines.collect())
    });
    let keyboard = vec![single_keys_switch::<H>(single_keys, k), own_keys::<H>(host.keyboard().keymap.is_changed(), k)];
    col().w_full().gap(space::LG).child(section(k, "Keyboard", keyboard)).children(lists)
}

fn single_keys_switch<H: SettingsHost>(on: bool, k: &Kit) -> El {
    let single_keys = Setting {
        key: "settings-single-keys",
        name: "Single-key shortcuts",
        detail: "Type one key to act, as in Gmail. Off, the dimmed keys below do nothing; the rest still work.",
    };
    single_keys.switch(k, on, |host: &mut H, on| host.make_choice(Choice::SingleKeys(on)))
}

/// How a shortcut is changed, beside the way back from every change once there is one.
fn own_keys<H: SettingsHost>(changed: bool, k: &Kit) -> El {
    let restore = Button::new("Restore All…")
        .disabled(!changed)
        .on_press(|host: &mut H, tx: &mut Tx| step(host, Event::RestoreAll, tx))
        .build(k)
        .key("settings-restore-shortcuts");
    setting(k, "Your own keys", "Click a shortcut below, then press the keys you want for it.", restore)
}

/// What `shortcut` does, over what became of the keys it came with where it hasn't those, beside the
/// keys it has. Pressing it changes them.
fn line<H: SettingsHost>(shortcut: &Shortcut, single_keys: bool, k: &Kit) -> El {
    let name = shortcut.name;
    let mut says = col().child(does(shortcut, k));
    if let Some(was) = was(shortcut) {
        let was = text(was).key(format!("{}-was", key(name))).font(k.ty.caption()).color(k.c.text_muted);
        says = says.child(was.truncate());
    }
    let has = if shortcut.keys.is_none() { "no keys".to_owned() } else { spoken(&shortcut.keys) };
    lined(shortcut, says, keycaps(shortcut, single_keys, k))
        .radius(k.radius.md)
        .hover_fill(k.c.hover)
        .focusable(true)
        .role("button")
        .label(format!("{}, {has}", shortcut.does))
        .on_press(move |host: &mut H, tx: &mut Tx| step(host, Event::Record(name), tx))
}

/// What became of the keys `shortcut` came with, when it hasn't those.
fn was(shortcut: &Shortcut) -> Option<String> {
    if !shortcut.is_changed() {
        let gone = shortcut.built_in.without(&shortcut.keys);
        return (!gone.is_none()).then(|| format!("{} went to another shortcut", spoken(&gone)));
    }
    Some(if shortcut.built_in.is_none() {
        "Yours, where there was none".to_owned()
    } else {
        format!("Yours, in place of {}", spoken(&shortcut.built_in))
    })
}

/// The line of `shortcut`: what it `says`, beside its keys or the field for new ones. One takes the
/// other's place at once, and the line opens over what comes under them, which it cuts off until
/// there is room.
fn lined(shortcut: &Shortcut, says: El, keys: El) -> El {
    let key = key(shortcut.name);
    let says = says.key(format!("{key}-does")).grow(1.0).min_w(0.0).child_exit(Transition::none());
    let keys = row().key(format!("{key}-keys")).center_y().child_exit(Transition::none()).child(keys);
    col()
        .w_full()
        .gap(space::SM)
        .px(space::MD)
        .py(space::SM)
        .clip_soft(0.0)
        // The line that waits closes as it loses the keyboard. A press leaves it there until the button
        // comes up, so that what it went down on, a button of that line or a line under it, is still
        // under the pointer then.
        .preserve_focus_on_press(true)
        .child(row().key(format!("{key}-line")).w_full().gap(space::MD).center_y().child(says).child(keys))
        .key(key)
}

/// The keycaps of `shortcut`: its single key (after its lead, when it has one: G then I), dimmed
/// while single keys are off, then its chords.
fn keycaps(shortcut: &Shortcut, single_keys: bool, k: &Kit) -> El {
    let key = key(shortcut.name);
    let quiet = |says: &'static str| text(says).font(k.ty.caption()).color(k.c.text_faint);
    let mut keys = row().gap(space::SM).center_y();
    if shortcut.keys.is_none() {
        return keys.child(quiet("None"));
    }
    if let Some(lead) = shortcut.keys.lead {
        keys = keys.child(single_caps(lead, single_keys, k).key(format!("{key}-lead"))).child(quiet("then"));
    }
    if let Some(single) = shortcut.keys.single {
        keys = keys.child(single_caps(single, single_keys, k).key(format!("{key}-single")));
    }
    for (at, &chord) in shortcut.keys.chords.iter().enumerate() {
        if at > 0 || shortcut.keys.single.is_some() {
            keys = keys.child(quiet("or"));
        }
        let key = if at == 0 { format!("{key}-chord") } else { format!("{key}-chord-{}", at + 1) };
        keys = keys.child(caps(chord, KeybindVariant::Neutral, k).key(key));
    }
    keys
}

/// The line of `shortcut` while it waits for its new keys, having `heard` some.
fn recording<H: SettingsHost>(shortcut: &Shortcut, heard: Heard, single_keys: bool, k: &Kit) -> El {
    let refused = matches!(heard, Heard::Refused(_));
    let awaited = match heard {
        Heard::Lead(lead) => row()
            .gap(space::SM)
            .center_y()
            .child(caps(single_chord(lead), KeybindVariant::Neutral, k))
            .child(text("then…").font(k.ty.ui).color(k.c.text_muted)),
        Heard::Nothing | Heard::Refused(_) => text("Press the new keys…").font(k.ty.ui).color(k.c.text_muted),
    };
    let field = row()
        .key(RECORDER)
        .px(space::SM)
        .py(space::XS)
        .center_y()
        .radius(k.radius.md)
        .fill(k.c.bg_base)
        .border(1.0, if refused { k.c.danger.border } else { k.c.border_focus })
        .focusable(true)
        .role("button")
        .label(format!("New keys for {}", unfinished(shortcut.does)))
        .on_key(typed::<H>)
        .child(awaited.a11y_hidden());
    let says = text(advice(shortcut, heard, single_keys))
        .key(format!("{RECORDER}-says"))
        .font(k.ty.caption())
        .color(if refused { k.c.danger.fg } else { k.c.text_muted })
        .role(if refused { "alert" } else { "status" })
        .wrap()
        .grow(1.0)
        .min_w(0.0);
    let mut ways = row().gap(space::XS).center_y();
    if shortcut.keys != shortcut.built_in {
        ways = ways.child(way::<H>("Restore", Event::Restore, k));
    }
    if !shortcut.keys.is_none() {
        ways = ways.child(way::<H>("Remove", Event::Remove, k));
    }
    ways = ways.child(way::<H>("Cancel", Event::Cancel, k));
    let under = row().key(format!("{RECORDER}-under")).w_full().gap(space::MD).center_y().child(says).child(ways);
    let name = shortcut.name;
    lined(shortcut, col().child(does(shortcut, k)), field)
        .on_focus_within_change(move |host: &mut H, within, _| {
            if !within {
                left(host, name);
            }
        })
        .child(under)
}

/// What `shortcut` does, as its line names it.
fn does(shortcut: &Shortcut, k: &Kit) -> El {
    text(shortcut.does).font(k.ty.ui).color(k.c.text_base)
}

/// A button under the field of new keys, that does `event` in place of a key press.
fn way<H: SettingsHost>(says: &'static str, event: Event, k: &Kit) -> El {
    Button::new(says)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(move |host: &mut H, tx: &mut Tx| step(host, event, tx))
        .build(k)
        .key(format!("{RECORDER}-{}", says.to_lowercase()))
}

/// What the person reads as they choose keys for `shortcut`: what it takes, or why it didn't take
/// those they pressed.
fn advice(shortcut: &Shortcut, heard: Heard, single_keys: bool) -> String {
    let held = match KeyPlatform::current() {
        KeyPlatform::Mac => "⌘, ⌃ or ⌥",
        _ => "Ctrl or Alt",
    };
    match heard {
        Heard::Nothing if shortcut.reads == Reads::Writing || !single_keys => {
            format!("Hold {held} with a key. Escape cancels.")
        }
        Heard::Nothing => format!("One key, or {held} held with it. Escape cancels."),
        Heard::Lead(lead) => format!("{} waits for the key after it.", single_chord(lead).label()),
        Heard::Refused(Refusal::SingleKeysOff) => {
            format!("Single-key shortcuts are off. Turn them on above, or hold {held} too.")
        }
        Heard::Refused(Refusal::Types) => format!("That key is for writing the message. Hold {held} with it."),
        Heard::Refused(Refusal::Presses) => {
            "Space presses the button the keyboard is on. Choose another key.".to_owned()
        }
        Heard::Refused(Refusal::Kept(chord)) => {
            format!("{} belongs to the system or to text. Choose other keys.", chord.label())
        }
    }
}

/// What the page asks, over the panel.
pub(crate) fn overlay<H: SettingsHost>(host: &H, k: &Kit, layer: &mut Vec<El>) {
    let agree = |host: &mut H, tx: &mut Tx| step(host, Event::Agree, tx);
    let cancel = |host: &mut H, tx: &mut Tx| step(host, Event::Cancel, tx);
    let stay = Answer { says: "Cancel", key: "settings-keep-shortcuts", variant: ButtonVariant::Neutral };
    match host.settings().changing() {
        Changing::Idle | Changing::Recording { .. } => {}
        Changing::Asking(taking) => {
            let Some((title, says)) = question(taking, &host.shortcuts()) else { return };
            let go = if taking.restoring { "Restore" } else { "Use Here" };
            Confirm {
                key: "settings-take-shortcut",
                title: dialog_title(&title),
                body: Some(dialog_text(k, says)),
                go: Answer { says: go, key: "settings-take-shortcut-go", variant: ButtonVariant::Submit },
                stay,
                stay_first: false,
            }
            .build(k, agree, cancel, layer);
        }
        Changing::RestoringAll => Confirm {
            key: "settings-restore-all-shortcuts",
            title: "Restore every shortcut?".to_owned(),
            body: Some(dialog_text(k, "The keys you chose give way to those Ore comes with.")),
            go: Answer { says: "Restore All", key: "settings-restore-all-go", variant: ButtonVariant::Submit },
            stay,
            stay_first: false,
        }
        .build(k, agree, cancel, layer),
    }
}

/// What is asked before `taking` keys from others, and what it says of them.
fn question(taking: &Taking, groups: &[ShortcutGroup]) -> Option<(String, String)> {
    let listed = || groups.iter().flat_map(|group| group.shortcuts.iter().map(move |shortcut| (group.title, shortcut)));
    let (_, shortcut) = listed().find(|(_, shortcut)| shortcut.name == taking.name)?;
    let does = unfinished(shortcut.does);
    let from: Vec<String> = listed()
        .filter(|(_, other)| taking.from.contains(&other.name))
        .map(|(group, other)| format!("{} ({group})", unfinished(other.does)))
        .collect();
    let keys = spoken(&taking.keys);
    let title =
        if taking.restoring { format!("Restore the keys of {does}?") } else { format!("Use {keys} for {does}?") };
    Some((title, format!("{} will no longer have {keys}.", and(&from))))
}

/// Takes in what the person did on the page: carries out what it changes, and gives the keyboard to
/// the field of new keys while a shortcut waits for them, then back to its line once that is over.
fn step<H: SettingsHost>(host: &mut H, event: Event, tx: &mut Tx) {
    let board = Board { shortcuts: listed(host), single_keys: host.choices().single_keys };
    let changing = host.settings_mut().changing_mut();
    let about = changing.name();
    let effect = changing.step(event, &board);
    match (event, about, &*changing) {
        (Event::Record(_), _, _) => tx.focus(RECORDER, false),
        (_, Some(name), Changing::Idle) => tx.focus(key(name), matches!(event, Event::Typed(_))),
        _ => {}
    }
    match effect {
        Some(Effect::Change(changes)) => host.change_shortcuts(changes),
        Some(Effect::RestoreAll) => host.restore_shortcuts(),
        None => {}
    }
}

/// Every shortcut on the page.
fn listed<H: SettingsHost>(host: &H) -> Vec<Shortcut> {
    host.shortcuts().into_iter().flat_map(|group| group.shortcuts).collect()
}

/// A key pressed for the shortcut that waits. Escape, on its own, leaves it as it was, and Tab goes
/// on to the buttons under the field.
fn typed<H: SettingsHost>(host: &mut H, event: &KeyEvent, tx: &mut Tx) -> bool {
    match event.key {
        Key::Tab if is_bare(event) => return false,
        Key::Escape if is_bare(event) => step(host, Event::Cancel, tx),
        // The key that pressed the line, still held, is none of the new ones.
        _ if tx.key_repeat() => {}
        _ => {
            let typed = Typed::of(event, &listed(host), tx);
            step(host, Event::Typed(typed), tx);
        }
    }
    true
}

/// The keyboard went somewhere else than the line of shortcut `name`: it waits no more. Another may
/// wait by then, when its line is where the keyboard went.
fn left<H: SettingsHost>(host: &mut H, name: &str) {
    let changing = host.settings_mut().changing_mut();
    if matches!(changing, Changing::Recording { name: waits, .. } if *waits == name) {
        *changing = Changing::Idle;
    }
}

/// The element key of the line of shortcut `name`.
fn key(name: &str) -> String {
    format!("settings-shortcut-{name}")
}

/// `does` within a sentence: "Go to Date" for "Go to Date…".
fn unfinished(does: &str) -> &str {
    does.trim_end_matches('…')
}

/// `names` as a sentence lists them: "A", "A and B", "A, B and C".
fn and(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [others @ .., last] => format!("{} and {last}", others.join(", ")),
    }
}

/// `keys` as a sentence says them: "R or ⌥⌘R", "G then I".
fn spoken(keys: &Keys) -> String {
    let single = keys.single.map(|single| match keys.lead {
        Some(lead) => format!("{} then {}", single_chord(lead).label(), single_chord(single).label()),
        None => single_chord(single).label(),
    });
    single.into_iter().chain(keys.chords.iter().map(Chord::label)).collect::<Vec<_>>().join(" or ")
}

/// `key`'s keycaps; while single keys are off, dimmed and named as off.
fn single_caps(key: char, single_keys: bool, k: &Kit) -> El {
    let chord = single_chord(key);
    if single_keys {
        return caps(chord, KeybindVariant::Neutral, k);
    }
    let named = format!("{}, turned off", platform_keycaps(chord).join(" "));
    caps(chord, KeybindVariant::Ghost, k).label(named)
}

fn caps(chord: Chord, variant: KeybindVariant, k: &Kit) -> El {
    Keybind::new(&platform_keycaps(chord)).variant(variant).build(k)
}

/// The keys of `chord` as this platform names them: ⇧⌘R on a Mac, Ctrl Shift R elsewhere.
fn platform_keycaps(chord: Chord) -> Vec<String> {
    chord.keycaps_on(KeyPlatform::current())
}

#[cfg(test)]
mod tests;
