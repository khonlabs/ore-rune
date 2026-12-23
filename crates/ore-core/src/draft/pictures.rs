//! Pictures set among the words of a draft, as Gmail's Insert Photo sets them: each is a
//! [`Mark::Picture`](crate::formatting::Mark::Picture) over text that names it, and goes with the
//! message's HTML under a Content-ID of its own.

use super::Draft;

impl Draft {
    /// Content-IDs for pictures set in it now: those no picture of its own, or of the message it
    /// encloses, goes by. Plain and in lowercase, as Content-IDs are kept, so the HTML names each as
    /// it is (`cid:`).
    pub fn new_picture_ids(&self) -> impl Iterator<Item = String> + '_ {
        let own: String =
            self.id.as_str().chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect();
        let taken = |id: &str| {
            let enclosed = self.enclosure.iter().flat_map(|enclosure| &enclosure.images);
            self.holds_picture(id) || enclosed.into_iter().any(|picture| picture.content_id == id)
        };
        (1u32..).map(move |n| format!("ore_{n}_{own}")).filter(move |id| !taken(id))
    }

    /// Whether it holds picture `id`: its words can be set with it.
    pub fn holds_picture(&self, id: &str) -> bool {
        self.pictures.iter().any(|picture| picture.content_id == id)
    }
}

/// The text a picture called `name` is set over, as Gmail writes a picture in plain text:
/// `[image: name]`, on one line.
pub fn picture_label(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_control() || c == ']' { ' ' } else { c }).collect();
    let name = name.trim();
    if name.is_empty() { "[image]".to_owned() } else { format!("[image: {name}]") }
}

#[cfg(test)]
mod tests;
