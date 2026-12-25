//! The header a mail program writes over the message it answers or passes on under its own: who
//! wrote it and when, a line each, in the language the person who answered has their mail in ("From:
//! … Sent: …", "จาก: … ส่ง: …"). Outlook writes one over every reply.
//!
//! People write lines like those themselves, over a trip ("From: Bangkok … Date: …") or a memo. A
//! mail program says when a message was sent, or, where it only gives a date, by which address.

/// The longest line read as one a mail program writes, in characters.
pub(super) const MAX_LINE: usize = 300;

/// The lines a mail program writes to start the message passed on or answered under its own.
const MARKERS: [&str; 3] = ["original message", "forwarded message", "begin forwarded message:"];

/// The most characters before the colon of a line that says who or when.
const MAX_LABEL: usize = 24;

/// The fewest characters a line drawn across the page in plain text has.
const DRAWN: usize = 5;

/// What the lines of a header are called in one language.
struct Words {
    from: &'static [&'static str],
    /// When it was sent, as nothing but mail says it.
    sent: &'static [&'static str],
    /// A date, which may be of anything.
    date: &'static [&'static str],
}

/// Outlook's own words first in each, then those of the programs that write a header as it does.
const LANGUAGES: [Words; 24] = [
    Words { from: &["From"], sent: &["Sent"], date: &["Date"] },
    Words {
        from: &["จาก"], sent: &["ส่ง", "ส่งเมื่อ", "ส่งแล้ว", "วันที่ส่ง"], date: &["วันที่"]
    },
    Words { from: &["Von"], sent: &["Gesendet"], date: &["Datum"] },
    Words { from: &["De"], sent: &["Envoyé", "Date d'envoi", "Date d’envoi"], date: &["Date"] },
    Words { from: &["De"], sent: &["Enviado", "Enviado el"], date: &["Fecha"] },
    Words { from: &["De"], sent: &["Enviado", "Enviada", "Enviado em", "Enviada em"], date: &["Data"] },
    Words { from: &["Da"], sent: &["Inviato"], date: &["Data"] },
    Words { from: &["Van"], sent: &["Verzonden"], date: &["Datum"] },
    Words { from: &["Från"], sent: &["Skickat"], date: &["Datum"] },
    Words { from: &["Fra"], sent: &["Sendt"], date: &["Dato"] },
    Words { from: &["Lähettäjä"], sent: &["Lähetetty"], date: &["Päivämäärä"] },
    Words {
        from: &["Od"], sent: &["Wysłano", "Wysłane", "Odesláno", "Odoslané"], date: &["Data", "Datum", "Dátum"]
    },
    Words { from: &["Feladó"], sent: &["Elküldve"], date: &["Dátum"] },
    Words { from: &["De la"], sent: &["Trimis"], date: &["Data"] },
    Words { from: &["От"], sent: &["Отправлено"], date: &["Дата"] },
    Words { from: &["Від"], sent: &["Надіслано"], date: &["Дата"] },
    Words { from: &["Από"], sent: &["Στάλθηκε"], date: &["Ημερομηνία"] },
    Words { from: &["Kimden", "Gönderen"], sent: &["Gönderildi", "Gönderme Tarihi"], date: &["Tarih"] },
    Words { from: &["Từ"], sent: &["Đã gửi", "Gửi", "Đã Gửi"], date: &["Ngày"] },
    Words { from: &["Dari", "Daripada"], sent: &["Dikirim", "Terkirim", "Dihantar"], date: &["Tanggal", "Tarikh"] },
    Words { from: &["差出人", "送信者"], sent: &["送信日時", "送信日"], date: &["日付", "日時"] },
    Words { from: &["보낸 사람", "보낸사람"], sent: &["보낸 날짜", "보낸날짜"], date: &["날짜"] },
    Words {
        from: &["发件人", "寄件者", "寄件人"],
        sent: &["发送时间", "发送日期", "寄件日期"],
        date: &["日期", "时间"],
    },
    Words {
        from: &["מאת", "من"], sent: &["נשלח", "تم الإرسال"], date: &["תאריך", "التاريخ"]
    },
];

/// Where a header over another message starts in `content`, at a line's start: a marker line
/// ("-----Original Message-----"), or the line that says who wrote it, one that says when after it.
/// A line drawn over it starts it.
pub(super) fn start(content: &str) -> Option<usize> {
    let lines: Vec<(usize, &str)> = super::lines(content).collect();
    let labelled: Vec<(usize, &str, &str)> =
        lines.iter().enumerate().filter_map(|(n, (_, line))| label(line).map(|(name, says)| (n, name, says))).collect();
    // The last line that says when, by the language it says it in: every line above it is under it.
    let last = |words: fn(&Words) -> &'static [&'static str]| -> Vec<Option<usize>> {
        let says_when = |language: &Words| {
            let named = |name: &str| words(language).contains(&name);
            labelled.iter().rev().find(|(_, name, _)| named(name)).map(|&(n, ..)| n)
        };
        LANGUAGES.iter().map(says_when).collect()
    };
    let (sent, dated) = (last(|language| language.sent), last(|language| language.date));
    let opens = |&&(n, name, says): &&(usize, &str, &str)| {
        LANGUAGES.iter().enumerate().any(|(language, words)| {
            let follows = |when: Option<usize>| when.is_some_and(|when| when > n);
            words.from.contains(&name) && (follows(sent[language]) || says.contains('@') && follows(dated[language]))
        })
    };
    let header = labelled.iter().find(opens).map(|&(n, ..)| n);
    let marker = lines.iter().position(|(_, line)| is_marker(line));
    let mut first = header.into_iter().chain(marker).min()?;
    // Drawn over it, by itself or round what the program calls the message under it, in any language.
    while let Some(above) = first.checked_sub(1).filter(|&above| is_ruled(lines[above].1)) {
        first = above;
    }
    Some(lines[first].0)
}

/// Whether `line` is one a mail program writes over the message under it, as [`MARKERS`] are.
fn is_marker(line: &str) -> bool {
    let line = line.trim();
    line.len() <= MAX_LINE
        && MARKERS.contains(&line.trim_matches(|c: char| c == '-' || c.is_whitespace()).to_lowercase().as_str())
}

/// Whether `line` is one drawn across the page in plain text: of nothing but dashes or
/// underscores, or of dashes round a few words.
pub(super) fn is_ruled(line: &str) -> bool {
    let line = line.trim();
    let words = line.trim_matches(['-', '_']);
    let drawn = line.chars().count() - words.chars().count();
    drawn >= DRAWN && (words.is_empty() || line.len() <= MAX_LINE && line.starts_with("--") && line.ends_with("--"))
}

/// What `line` says of what, where it is "Name: what it says": the name, and that. Plain text
/// made of a page keeps the stars round a bold name, French the space before the colon.
fn label(line: &str) -> Option<(&str, &str)> {
    let bare = |c: char| c.is_whitespace() || matches!(c, '*' | '\u{200e}' | '\u{200f}');
    let (at, colon) = line.char_indices().take(MAX_LABEL + 1).find(|(_, c)| matches!(c, ':' | '：'))?;
    let name = line[..at].trim_matches(bare);
    (!name.is_empty()).then(|| (name, &line[at + colon.len_utf8()..]))
}

#[cfg(test)]
mod tests;
