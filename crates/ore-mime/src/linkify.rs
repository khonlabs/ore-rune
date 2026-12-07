//! Plain text as HTML: escaped, with its web addresses made links.

use ore_core::document::web_addresses;

/// `text` escaped for HTML, with every `http://` and `https://` address a link. Addresses are found
/// in the text as written, then escaped: found after escaping, `<https://x.example>` would link to
/// `https://x.example&gt;`. Linear however the text is crafted.
pub fn to_html(text: &str) -> String {
    let mut html = String::with_capacity(text.len());
    let mut copied = 0;
    for link in web_addresses(text) {
        escape_into(&text[copied..link.start], &mut html);
        let url = &text[link.clone()];
        html.push_str("<a href=\"");
        escape_into(url, &mut html);
        html.push_str("\">");
        escape_into(url, &mut html);
        html.push_str("</a>");
        copied = link.end;
    }
    escape_into(&text[copied..], &mut html);
    html
}

/// Appends `text` escaped for an element's content or a quoted attribute value.
pub fn escape_into(text: &str, html: &mut String) {
    for c in text.chars() {
        match c {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '"' => html.push_str("&quot;"),
            _ => html.push(c),
        }
    }
}

#[cfg(test)]
mod tests;
