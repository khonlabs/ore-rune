//! Reading a key as a single-key shortcut whatever script the keyboard types. On a Thai layout
//! the E key types "ำ" and Shift-1 "+"; macOS reads shortcuts through the Latin layout the person
//! keeps alongside, and so does Ore: on a layout that types Latin letters a key means what it
//! types (Dvorak's E is E wherever it sits), and on one that types another script it means what a
//! US keyboard has in its place.

use rune::PhysicalKeyCode;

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
    if base.unwrap_or(typed).is_ascii() {
        return Some(typed);
    }
    let (plain, shifted) = us(physical?)?;
    Some(if shift { shifted } else { plain })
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
