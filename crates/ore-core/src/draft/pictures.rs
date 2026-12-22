//! Pictures set among the words of a draft, as Gmail's Insert Photo sets them: each is a
//! [`Mark::Picture`](crate::formatting::Mark::Picture) over text that names it, and goes with the
//! message's HTML under a Content-ID of its own.

use super::Draft;
use crate::formatting::Mark;

impl Draft {
    /// A Content-ID for a picture set in it now: one no picture of its own, or of the message it
    /// encloses, goes by. Plain and in lowercase, as Content-IDs are kept, so the HTML names it as
    /// it is (`cid:`).
    pub fn new_picture_id(&self) -> String {
        let own: String =
            self.id.as_str().chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect();
        let taken = |id: &str| {
            let enclosed = self.enclosure.iter().flat_map(|enclosure| &enclosure.images);
            self.pictures.iter().chain(enclosed).any(|picture| picture.content_id == id)
        };
        (1..).map(|n| format!("ore_{n}_{own}")).find(|id| !taken(id)).unwrap_or_default()
    }

    /// The Content-IDs of the pictures set among its words that it doesn't hold: words copied out of
    /// another message came without them.
    pub fn pictures_lacking(&self) -> Vec<String> {
        let mut lacking: Vec<String> = Vec::new();
        for marked in &self.formatting.marks {
            if let Mark::Picture(id) = &marked.mark
                && !lacking.contains(id)
                && !self.pictures.iter().any(|picture| picture.content_id == *id)
            {
                lacking.push(id.clone());
            }
        }
        lacking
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
