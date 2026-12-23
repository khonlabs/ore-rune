//! The pictures among words copied out of a web page, a document or a message elsewhere: a page's
//! HTML names each by an address, and says how large it showed and what it stands for.

use icu_properties::CodePointSetData;
use icu_properties::props::{Emoji, EmojiComponent};

/// A picture among copied words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopiedPicture {
    /// Where its bytes are, as the page writes it: on the web, or in the address itself (`data:`).
    /// It is what tells it from the others among the words.
    pub address: String,
    pub shows: Shows,
}

/// What a copied picture showed the person who copied it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shows {
    /// Nothing: a spacer, a tracking pixel, or one the page hides.
    Nothing,
    /// An emoji a page draws for itself, as the emoji it is.
    Emoji(String),
    Picture {
        /// What the page calls it, when it does.
        name: Option<String>,
        /// How wide and tall it showed, in points, where the page says.
        width: Option<u32>,
        height: Option<u32>,
    },
}

/// Whether `words` are emoji and nothing else, such as a page draws as pictures of its own: digits
/// are parts of emoji too (`1️⃣`), and none by themselves.
pub fn is_emoji(words: &str) -> bool {
    let (emoji, component) = (CodePointSetData::new::<Emoji>(), CodePointSetData::new::<EmojiComponent>());
    !words.is_ascii() && words.chars().all(|c| emoji.contains(c) || component.contains(c))
}

#[cfg(test)]
mod tests;
