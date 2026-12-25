use super::*;

#[test]
fn subjects_say_once_that_they_answer() {
    assert_eq!(reply_subject("Lunch"), "Re: Lunch");
    assert_eq!(reply_subject("  RE: Lunch "), "RE: Lunch");
    assert_eq!(reply_subject("re:Lunch"), "re:Lunch");
    assert_eq!(reply_subject("Fwd: Lunch"), "Re: Fwd: Lunch");
    assert_eq!(reply_subject(""), "Re:");
    assert_eq!(reply_subject("Re:"), "Re:");
    assert_eq!(reply_subject("Ré: ข่าว"), "Re: Ré: ข่าว", "a word like it isn't it");
    assert_eq!(forward_subject("Lunch"), "Fwd: Lunch");
    assert_eq!(forward_subject("FW: Lunch"), "FW: Lunch");
    assert_eq!(forward_subject("fwd: Lunch"), "fwd: Lunch");
    assert_eq!(forward_subject("Re: Lunch"), "Fwd: Re: Lunch");
    assert_eq!(forward_subject(" "), "Fwd:");
}

#[test]
fn a_subject_that_says_it_answers_in_another_language_or_counts_isnt_told_so_again() {
    for reply in [
        "AW: Termin",
        "Antw: Afspraak",
        "SV: Møte",
        "Odp: Spotkanie",
        "RIF: Riunione",
        "Vá: Ebéd",
        "VÁ: Ebéd",
        "ΑΠ: Θέμα",
        "ตอบ: นัดหมาย",
        "ตอบกลับ: นัดหมาย",
        "回复：午餐",
        "答复: 午餐",
        "回覆：午餐",
        "Re[2]: Lunch",
        "RE (3): Lunch",
        "Re : Déjeuner",
        "Re：Lunch",
    ] {
        assert_eq!(reply_subject(reply), reply);
        assert_eq!(forward_subject(reply), format!("Fwd: {reply}"));
    }
    for forward in ["WG: Termin", "TR: Réunion", "RV: Reunión", "ENC: Reunião", "ส่งต่อ: นัดหมาย", "转发：午餐"]
    {
        assert_eq!(forward_subject(forward), forward);
        assert_eq!(reply_subject(forward), format!("Re: {forward}"));
    }
}

#[test]
fn subjects_reduce_to_what_names_the_conversation() {
    for (subject, base) in [
        ("Re: Fwd: Budget", "budget"),
        ("RE[2]: [ore-dev]  Budget\tplan", "budget plan"),
        ("AW: Antw: SV: tr: Termin", "termin"),
        ("Re (3): no", "no"),
        ("Re : Déjeuner", "déjeuner"),
        ("ตอบกลับ: ส่งต่อ: นัดหมาย", "นัดหมาย"),
        ("回复：答复: 午餐", "午餐"),
        ("Odp: RV: Lunch", "lunch"),
        ("Réponse: hello", "réponse: hello"),
        ("Report: the numbers", "report: the numbers"),
        ("Re", "re"),
        ("Re:", ""),
        ("ไม่มี prefix", "ไม่มี prefix"),
    ] {
        assert_eq!(base_subject(subject), base, "{subject:?}");
    }
}
