use super::*;

/// What `content` leaves over the header in it: all of it where it has none.
fn over(content: &str) -> &str {
    start(content).map_or(content, |at| &content[..at])
}

#[test]
fn a_header_is_found_in_the_language_it_is_written_in() {
    for header in [
        "From: Ploy\nSent: Monday, 7 December 2026 09:41\nTo: Nok\nSubject: Budget",
        "จาก:\u{a0}Ploy <ploy@ore.example>\nส่ง:\u{a0}7 ธันวาคม 2569 9:41\nถึง: Nok\nเรื่อง: งบประมาณ",
        "Von: Ploy\nGesendet: Montag, 7. Dezember 2026 09:41\nAn: Nok\nBetreff: Budget",
        "De\u{a0}: Ploy\nEnvoyé\u{a0}: lundi 7 décembre 2026 09:41\nÀ\u{a0}: Nok\nObjet\u{a0}: Budget",
        "От:\u{a0}Ploy\nОтправлено:\u{a0}\u{200e}понедельник\nКому:\u{a0}Nok",
        "差出人: Ploy\n送信日時: 2026年12月7日 9:41\n宛先: Nok\n件名: 予算",
        "发件人：Ploy\n发送时间：2026年12月7日 9:41\n收件人：Nok\n主题：预算",
        "*From:* Ploy <ploy@ore.example>\n*Sent:* Monday, 7 December 2026 09:41\n*To:* Nok",
        "From: Ploy <ploy@ore.example>\nSubject: Budget\nDate: 7 December 2026 at 09:41\nTo: Nok",
    ] {
        assert_eq!(over(&format!("See below.\n{header}")), "See below.\n", "{header}");
    }
}

#[test]
fn lines_people_write_themselves_are_no_header() {
    for written in [
        "Your trip is booked.\nFrom: Bangkok (BKK)\nTo: Osaka (KIX)\nDate: 23 November 2026",
        "To: All staff\nFrom: Human Resources\nDate: 1 January 2027\nSubject: Holidays",
        "จาก: กรุงเทพ\nถึง: โอซาก้า\nวันที่: 23 พฤศจิกายน 2569",
        "From: the team, with thanks.",
        "Sent: yes\nFrom: Ploy",
        // Who in one language and when in another is nobody's mail program.
        "Von: Berlin\nSent: Monday",
    ] {
        assert_eq!(over(written), written);
    }
}

#[test]
fn a_line_drawn_over_a_header_starts_it() {
    let drawn = "________________________________\nFrom: Ploy\nSent: Monday";
    assert_eq!(over(&format!("Yes.\n{drawn}")), "Yes.\n");
    // Round what the program calls the message under it, in whatever language.
    let called = "-----Ursprüngliche Nachricht-----\nVon: Ploy\nGesendet: Montag";
    assert_eq!(over(&format!("Ja.\n{called}")), "Ja.\n");
    assert_eq!(over("Yes.\n-----Original Message-----\nFrom: Ploy"), "Yes.\n");
    assert_eq!(over("One\n----------\nTwo"), "One\n----------\nTwo", "a line alone is the writer's own");
}

#[test]
fn a_line_is_ruled_by_what_is_drawn() {
    assert!(is_ruled("________________________________") && is_ruled(" ----- ") && is_ruled("-----Budget-----"));
    assert!(!is_ruled("--") && !is_ruled("") && !is_ruled("- a point") && !is_ruled("a-----"));
}
