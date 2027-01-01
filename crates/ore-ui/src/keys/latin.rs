//! Reading a key as a shortcut whatever script the keyboard types. On a Thai layout the E key types
//! "ำ" and the 2 key "/"; macOS reads shortcuts through the Latin layout the person keeps alongside,
//! and so does Ore: on a layout of Latin letters a key means what it types (Dvorak's E is E wherever
//! it sits), and on one of another script it means what a US keyboard has in its place, be it a letter,
//! a digit or a sign. Which of the two a layout is can't be told from the one key pressed, as the
//! Thai "/" is a Latin sign, so the system's word on the layout is kept as the person goes from one
//! to another ([`follow_input_source`]).

use std::cell::Cell;

use rune::{InputSource, Mods, PhysicalKeyCode};

/// What the keys of a keyboard layout type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Script {
    Latin,
    /// Thai, Greek, Arabic: shortcuts are read by where a key sits.
    Other,
}

thread_local! {
    /// The layout the person types on, Latin until the system says. It is the keyboard's, not a window's, and
    /// only the thread that hears keys reads it.
    static LAYOUT: Cell<Script> = const { Cell::new(Script::Latin) };
}

/// Takes in that the person types through `source` from now on.
pub fn follow_input_source(source: &InputSource) {
    LAYOUT.set(script_of(source, label));
}

/// The script `source` types. macOS says outright; elsewhere, and under an input method, whose keys
/// are those of the layout below it, the `label`s of the keys tell.
fn script_of(source: &InputSource, label: impl Fn(PhysicalKeyCode) -> Option<char>) -> Script {
    let says = source.ascii_capable.filter(|_| !source.uses_ime);
    let has_latin_labels = || !US.iter().filter_map(|&(place, ..)| label(place)).any(is_of_another_script);
    if says.unwrap_or_else(has_latin_labels) { Script::Latin } else { Script::Other }
}

/// What the key at `physical` types on the layout in use, as the system names it.
fn label(physical: PhysicalKeyCode) -> Option<char> {
    let key = rune::Shortcut::from_physical_key(physical, Mods::NONE).ok()?;
    key.keycaps().last()?.chars().next()
}

/// Whether `typed` is a letter or a sign of another script than Latin, whose signs, accents and
/// currencies are as good as its letters.
fn is_of_another_script(typed: char) -> bool {
    !matches!(typed, '\0'..='\u{36f}' | '\u{1e00}'..='\u{1eff}' | '\u{2000}'..='\u{2bff}')
}

/// Whether the key that types `own` with nothing held is read by where it sits: the layout is another
/// script's or, where the system said nothing of it, this key of it is.
pub(super) fn is_read_by_place(own: char) -> bool {
    LAYOUT.get() == Script::Other || is_of_another_script(own)
}

/// The character the key typing `typed` means as a shortcut: `base` is what the key types on
/// the layout with no modifiers, `physical` where it sits. `None` for anything but a single
/// character, or a key in another script with nowhere to place it.
pub(super) fn shortcut_char(
    typed: &str,
    base: Option<char>,
    physical: Option<PhysicalKeyCode>,
    shift: bool,
) -> Option<char> {
    let mut chars = typed.chars();
    let typed = chars.next().filter(|_| chars.next().is_none())?;
    // A key that comes with no layout behind it (a script's) is read by what it typed.
    if !is_read_by_place(base.unwrap_or(typed)) {
        return Some(typed);
    }
    match physical.and_then(us) {
        Some((plain, shifted)) => Some(if shift { shifted } else { plain }),
        // Space and the keypad type the same on every layout.
        None => Some(typed).filter(|&typed| !is_of_another_script(typed)),
    }
}

/// What the key at `physical` types on a US keyboard, without Shift and with it.
pub(super) fn us(physical: PhysicalKeyCode) -> Option<(char, char)> {
    US.iter().find(|(code, _, _)| *code == physical).map(|&(_, plain, shifted)| (plain, shifted))
}

/// The key that types `shifted` with Shift on a US keyboard: = for +.
pub(super) fn unshifted(shifted: char) -> Option<char> {
    US.iter().find(|(_, _, typed)| *typed == shifted).map(|&(_, plain, _)| plain)
}

/// What each key types on a US keyboard, without Shift and with it.
const US: [(PhysicalKeyCode, char, char); 47] = {
    use PhysicalKeyCode::*;
    [
        (KeyA, 'a', 'A'),
        (KeyB, 'b', 'B'),
        (KeyC, 'c', 'C'),
        (KeyD, 'd', 'D'),
        (KeyE, 'e', 'E'),
        (KeyF, 'f', 'F'),
        (KeyG, 'g', 'G'),
        (KeyH, 'h', 'H'),
        (KeyI, 'i', 'I'),
        (KeyJ, 'j', 'J'),
        (KeyK, 'k', 'K'),
        (KeyL, 'l', 'L'),
        (KeyM, 'm', 'M'),
        (KeyN, 'n', 'N'),
        (KeyO, 'o', 'O'),
        (KeyP, 'p', 'P'),
        (KeyQ, 'q', 'Q'),
        (KeyR, 'r', 'R'),
        (KeyS, 's', 'S'),
        (KeyT, 't', 'T'),
        (KeyU, 'u', 'U'),
        (KeyV, 'v', 'V'),
        (KeyW, 'w', 'W'),
        (KeyX, 'x', 'X'),
        (KeyY, 'y', 'Y'),
        (KeyZ, 'z', 'Z'),
        (Digit1, '1', '!'),
        (Digit2, '2', '@'),
        (Digit3, '3', '#'),
        (Digit4, '4', '$'),
        (Digit5, '5', '%'),
        (Digit6, '6', '^'),
        (Digit7, '7', '&'),
        (Digit8, '8', '*'),
        (Digit9, '9', '('),
        (Digit0, '0', ')'),
        (Minus, '-', '_'),
        (Equal, '=', '+'),
        (BracketLeft, '[', '{'),
        (BracketRight, ']', '}'),
        (Backslash, '\\', '|'),
        (Semicolon, ';', ':'),
        (Quote, '\'', '"'),
        (Backquote, '`', '~'),
        (Comma, ',', '<'),
        (Period, '.', '>'),
        (Slash, '/', '?'),
    ]
};

#[cfg(test)]
mod tests;
