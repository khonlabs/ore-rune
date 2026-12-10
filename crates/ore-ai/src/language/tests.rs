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
fn mail_in_other_letters_is_foreign_and_mail_that_cannot_be_told_is_not() {
    let english = "Could you send the signed contract before Friday, please?";
    let thai = "รบกวนส่งสัญญาที่เซ็นแล้วให้ก่อนวันศุกร์นะครับ ขอบคุณมากครับ";
    assert!(Language::Thai.is_foreign(english));
    assert!(!Language::Thai.is_foreign(thai));
    assert!(Language::English.is_foreign(thai));
    // French and English share their letters: only the person can tell.
    assert!(!Language::English.is_foreign("Pourriez-vous envoyer le contrat signé avant vendredi ?"));
    assert!(!Language::Thai.is_foreign("OK"));
}

#[test]
fn thai_mail_quoting_a_few_english_words_is_still_thai() {
    let mixed = "ขอ update เรื่อง budget ของ Q3 หน่อยครับ ว่าตอนนี้ไปถึงไหนแล้ว จะได้แจ้งทีมต่อ ขอบคุณครับ";
    assert_eq!(Script::of(mixed), Some(Script::Thai));
}
