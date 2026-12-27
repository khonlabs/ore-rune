//! A key pressed over a web page ([`from_browser`]), which its browser tells of as the page hears it, read
//! as the window hears its own.

use rune::{Key, KeyEvent, Mods, key_from_dom, physical_key_from_dom};

use super::latin;

/// The key a browser calls `key`, at `code` on the keyboard (the `KeyboardEvent` members of those names),
/// pressed with `mods` held. One that types another script than Latin is what a US keyboard has in its
/// place, as a shortcut means it. None for one Rune has no name for.
pub fn from_browser(key: &str, code: &str, mods: Mods) -> Option<KeyEvent> {
    let key = match key_from_dom(key)? {
        Key::Text(typed) => {
            let typed = latin::shortcut_char(&typed, None, physical_key_from_dom(code), mods.shift)?;
            if mods.cmd { Key::Command(typed.to_ascii_lowercase()) } else { Key::Text(typed.to_string()) }
        }
        named => named,
    };
    Some(KeyEvent { key, mods })
}

#[cfg(test)]
mod tests;
