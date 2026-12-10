use super::*;

#[test]
fn every_language_is_kept_by_a_code_of_its_own() {
    for language in Language::ALL {
        assert_eq!(Language::coded(language.code()), Some(language));
        assert!(!language.name().is_empty());
        assert!(!language.own_name().is_empty());
    }
    let mut codes: Vec<&str> = Language::ALL.iter().map(|language| language.code()).collect();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), Language::ALL.len());
    assert_eq!(Language::coded("xx"), None);
}

#[test]
fn a_text_is_told_by_its_letters() {
    assert_eq!(Script::of("Could you send the signed contract before Friday, please?"), Some(Script::Latin));
    assert_eq!(Script::of("รบกวนส่งสัญญาที่เซ็นแล้วให้ก่อนวันศุกร์นะครับ ขอบคุณมากครับ"), Some(Script::Thai));
    assert_eq!(
        Script::of("金曜日までに署名済みの契約書を送っていただけますか。よろしくお願いします。"),
        Some(Script::Kana)
    );
    assert_eq!(Script::of("请在星期五之前把签好的合同发给我们，非常感谢您的配合与支持，祝好。"), Some(Script::Han));
    assert_eq!(
        Script::of("금요일까지 서명된 계약서를 보내주시겠어요? 감사합니다. 좋은 하루 되세요."),
        Some(Script::Hangul)
    );
    assert_eq!(Script::of("Пришлите, пожалуйста, подписанный договор до пятницы."), Some(Script::Cyrillic));
}

#[test]
fn a_text_too_short_to_say_is_in_no_script() {
    assert_eq!(Script::of("OK 123"), None);
    assert_eq!(Script::of(""), None);
    assert_eq!(Script::of("2026-12-10 14:05 #4821 (+66) 02 123 4567"), None);
}

#[test]
fn a_language_with_letters_of_its_own_is_told_by_them() {
    let thai = "รบกวนส่งสัญญาที่เซ็นแล้วให้ก่อนวันศุกร์นะครับ ขอบคุณมากครับ";
    assert_eq!(Language::of(thai), Some(Language::Thai));
    let japanese = "金曜日までに署名済みの契約書を送っていただけますか。よろしくお願いします。";
    assert_eq!(Language::of(japanese), Some(Language::Japanese));
    assert_eq!(
        Language::of("请在星期五之前把签好的合同发给我们，非常感谢您的配合与支持，祝好。"),
        Some(Language::Chinese)
    );
    assert_eq!(
        Language::of("금요일까지 서명된 계약서를 보내주시겠어요? 감사합니다. 좋은 하루 되세요."),
        Some(Language::Korean)
    );
    assert_eq!(Language::of("Пришлите, пожалуйста, подписанный договор до пятницы."), Some(Language::Russian));
    assert_eq!(Language::of("OK"), None, "too short to say");
}

#[test]
fn languages_that_share_their_letters_are_told_by_their_small_words() {
    let said = [
        (Language::English, "Thanks for the update. I will review it and get back to you tomorrow with our answer."),
        (
            Language::French,
            "Merci pour votre message, je vous envoie le contrat signé avant vendredi et nous restons à votre disposition.",
        ),
        (
            Language::German,
            "Vielen Dank für die Nachricht, ich schicke den Vertrag vor Freitag und wir melden uns mit der Antwort.",
        ),
        (
            Language::Spanish,
            "Gracias por el mensaje, le envío el contrato firmado antes del viernes y quedamos a su disposición para lo que necesite.",
        ),
        (
            Language::Italian,
            "Grazie per il messaggio, invio il contratto firmato prima di venerdì e sono a disposizione per ogni chiarimento che serve.",
        ),
        (
            Language::Dutch,
            "Bedankt voor het bericht, ik stuur het contract voor vrijdag en we horen graag van je of dat goed is.",
        ),
        (
            Language::Portuguese,
            "Obrigado pela mensagem, envio o contrato assinado antes de sexta e fico à disposição para o que você precisar, não hesite em falar com a equipe.",
        ),
        (
            Language::Vietnamese,
            "Cảm ơn anh đã gửi thông tin, tôi sẽ xem và trả lời cho anh trong ngày mai, có gì không rõ tôi sẽ hỏi lại.",
        ),
    ];
    for (language, text) in said {
        assert_eq!(Language::of(text), Some(language), "{text}");
    }
}

#[test]
fn a_text_that_could_be_either_of_two_languages_is_left_unsaid() {
    // Indonesian and Malay share nearly every small word.
    assert_eq!(
        Language::of("Terima kasih untuk pesan ini, saya akan kirim dokumen itu dengan segera dan kami tunggu."),
        None
    );
    // A line of names and numbers has no small words to go by.
    assert_eq!(Language::of("Invoice INV-2041 Bangkok Riverside Tower, Sukhumvit Road, Khlong Toei"), None);
}

#[test]
fn a_systems_locale_names_the_language_it_reads_in() {
    assert_eq!(Language::of_locale("th-TH"), Some(Language::Thai));
    assert_eq!(Language::of_locale("pt_BR.UTF-8"), Some(Language::Portuguese));
    assert_eq!(Language::of_locale("EN"), Some(Language::English));
    assert_eq!(Language::of_locale("sv-SE"), None);
    assert_eq!(Language::of_locale(""), None);
}

#[test]
fn thai_mail_quoting_a_few_english_words_is_still_thai() {
    let mixed = "ขอ update เรื่อง budget ของ Q3 หน่อยครับ ว่าตอนนี้ไปถึงไหนแล้ว จะได้แจ้งทีมต่อ ขอบคุณครับ";
    assert_eq!(Script::of(mixed), Some(Script::Thai));
}

#[test]
fn a_menu_names_a_language_as_its_writers_do_and_in_english() {
    assert_eq!(Language::English.title(), "English");
    assert_eq!(Language::Thai.title(), "ไทย · Thai");
    assert_eq!(Language::Japanese.title(), "日本語 · Japanese");
}
