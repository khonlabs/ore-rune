use super::*;

#[test]
fn ordinary_names_stay_as_they_are() {
    for name in ["รายงาน ประจำเดือน.pdf", "Q3 report (final).xlsx", "👩‍💻 notes.txt", "نامه\u{200C}ها.docx", "a.tar.gz"]
    {
        assert_eq!(sanitized(name).as_deref(), Some(name));
    }
}

#[test]
fn hidden_scalars_and_separators_go() {
    // "Invoice<RLO>fdp.command" reads as "Invoicednammoc.pdf".
    assert_eq!(sanitized("Invoice\u{202E}fdp.command").as_deref(), Some("Invoicefdp.command"));
    assert_eq!(sanitized("../a.pdf\r\nContent-Type: text/html").as_deref(), Some("-a.pdfContent-Type- text-html"));
    assert_eq!(sanitized("a\\b:c/d.txt").as_deref(), Some("a-b-c-d.txt"));
    assert_eq!(sanitized(".hidden.").as_deref(), Some("hidden"));
    assert_eq!(sanitized("\u{202E}\u{2066}  "), None);
}

#[test]
fn a_name_shown_is_bounded_and_keeps_its_end_and_extension() {
    let name = format!("{}\u{202E}fdp.command", "a".repeat(300));
    assert_eq!(sanitized(&name).unwrap(), format!("{}…{}fdp.command", "a".repeat(123), "a".repeat(120)));
    // An "extension" too long to be one is part of the name.
    let long_extension = sanitized(&format!("{}.{}", "b".repeat(100), "c".repeat(200))).unwrap();
    assert_eq!(long_extension, format!("{}.{}…{}", "b".repeat(100), "c".repeat(26), "c".repeat(127)));
    // Any number of marks can stand on one letter, which goes whole.
    let giant = format!("a{} v2.pdf", "\u{301}".repeat(100_000));
    assert_eq!(sanitized(&giant).as_deref(), Some("…v2.pdf"));
}

fn thai_report(version: u32) -> String {
    format!("รายงานผลการดำเนินงานและงบการเงินรวมประจำไตรมาสที่ 3 ปี 2569 ฉบับแก้ไขครั้งที่ {version}.pdf")
}

/// A Thai letter is three bytes: this name is 83 characters and 219 bytes, which every file system
/// takes.
#[test]
fn a_long_thai_name_is_shown_and_written_whole() {
    let name = thai_report(2);
    assert_eq!(sanitized(&name).as_deref(), Some(name.as_str()));
    for platform in [Platform::Mac, Platform::Linux, Platform::Windows] {
        assert_eq!(on_disk(&name, platform), name);
    }
}

#[test]
fn a_name_too_long_for_a_file_system_loses_its_middle() {
    let named = |version| format!("สำเนา {}", thai_report(version).repeat(2));
    let [second, third] = [2, 3].map(named);
    assert_eq!(sanitized(&second).as_deref(), Some(second.as_str()), "172 characters, shown whole");
    assert_eq!(on_disk(&second, Platform::Windows), second, "and 172 UTF-16 units");
    for platform in [Platform::Mac, Platform::Linux] {
        let written = on_disk(&second, platform);
        assert!(written.len() <= 255, "{} bytes", written.len());
        assert!(written.starts_with("สำเนา รายงานผล") && written.ends_with(" ฉบับแก้ไขครั้งที่ 2.pdf"), "{written}");
        assert_ne!(written, on_disk(&third, platform));
    }
    // An emoji is two UTF-16 units, and one of several people many: none is cut in two.
    let written = on_disk(&format!("{}.png", "👩‍💻".repeat(100)), Platform::Windows);
    assert_eq!(written, format!("{}…{}.png", "👩‍💻".repeat(25), "👩‍💻".repeat(25)));
    assert_eq!(on_disk(&format!("nul.{}", "a".repeat(300)), Platform::Windows).encode_utf16().count(), 255);
}

#[test]
fn a_free_name_is_numbered_until_no_one_has_it() {
    let free_of = |taken: &[&str], stem: &str| free(stem, "eml", Platform::Linux, |name| taken.contains(&name));
    assert_eq!(free_of(&[], "Plans"), "Plans.eml");
    assert_eq!(free_of(&["Plans.eml"], "Plans"), "Plans (2).eml");
    assert_eq!(free_of(&["Plans.eml", "Plans (2).eml"], "Plans"), "Plans (3).eml");
    assert_eq!(free_of(&[], "Re: Q3/Q4 v1.2"), "Re- Q3-Q4 v1.2.eml", "no part of it is an extension");
    assert_eq!(free_of(&[], " .. "), "attachment.eml");
}

/// The number stands at the end, where the name is as long as names get too.
#[test]
fn a_long_name_makes_room_for_its_number() {
    for platform in [Platform::Mac, Platform::Linux, Platform::Windows] {
        let stem = "ก".repeat(300);
        let first = free(&stem, "eml", platform, |_| false);
        let second = free(&stem, "eml", platform, |name| name == first);
        assert_ne!(first, second);
        assert!(second.ends_with("ก (2).eml"), "{second}");
        assert_eq!(on_disk(&second, platform), second, "a name its file systems take");
    }
}

#[test]
fn a_name_taken_already_gets_a_number_before_its_extension() {
    let numbered = |name, nth| numbered(name, nth, MAX_LEN, Platform::Linux);
    assert_eq!(numbered("Plan.pdf", 1), "Plan.pdf");
    assert_eq!(numbered("Plan.pdf", 2), "Plan (2).pdf");
    assert_eq!(numbered("notes", 11), "notes (11)");
    assert_eq!(numbered(".profile", 2), ".profile (2)");
    assert_eq!(numbered("1. What we agreed on Friday", 2), "1. What we agreed on Friday (2)");
}

#[test]
fn a_name_with_less_room_loses_its_middle_and_keeps_its_number_and_extension() {
    let long = format!("Site {}budget v2.xlsx", "a".repeat(200));
    for platform in [Platform::Linux, Platform::Windows] {
        for (nth, end) in [(1, "budget v2.xlsx"), (2, "budget v2 (2).xlsx")] {
            let name = numbered(&long, nth, 40, platform);
            assert!(name.starts_with("Site a") && name.ends_with(end), "{name}");
            assert!((38..=40).contains(&length_on(platform)(&name)), "cut by no more than it must be: {name}");
        }
    }
}

#[test]
fn escaped_names_show_what_cleaning_removes() {
    assert_eq!(escaped("Invoice\u{202E}fdp.command"), "Invoice[U+202E]fdp.command");
    assert_eq!(escaped("a\r\nb.pdf"), "a[U+000D][U+000A]b.pdf");
    let long = escaped(&"x".repeat(1_000));
    assert_eq!(long.chars().count(), MAX_ESCAPED_CHARS + 1);
    assert!(long.ends_with('…'));
    // Scripts with combining marks keep a full-length name.
    let thai = "ก่".repeat(MAX_ESCAPED_CHARS);
    assert_eq!(escaped(&thai), thai);
}

#[test]
fn escaping_one_huge_character_is_bounded() {
    let marks = format!("a{}.pdf", "\u{301}".repeat(100_000));
    let escaped = escaped(&marks);
    assert!(escaped.ends_with('…'));
    assert!(escaped.chars().count() <= MAX_ESCAPED_SCALARS + 1);
}

#[test]
fn a_name_cleaning_changed_says_what_it_was_sent_as() {
    let raw = "Invoice\u{202E}fdp.exe";
    let name = sanitized(raw).unwrap();
    assert_eq!(sent_as(raw, &name).as_deref(), Some("Invoice[U+202E]fdp.exe"));
    assert_eq!(sent_as("plan.pdf", "plan.pdf"), None);
}

#[test]
fn a_name_on_disk_is_one_the_file_system_takes() {
    for platform in [Platform::Mac, Platform::Linux, Platform::Windows] {
        assert_eq!(on_disk("Invoice 11.pdf", platform), "Invoice 11.pdf");
        assert_eq!(on_disk("", platform), "attachment");
        assert_eq!(on_disk("a/b:c.txt", platform), "a-b-c.txt", "cleaned, should it not have been");
    }
    assert_eq!(on_disk("What? <Draft>.txt", Platform::Mac), "What? <Draft>.txt");
    assert_eq!(on_disk("What? <Draft>.txt", Platform::Windows), "What- -Draft-.txt");
}

#[test]
fn a_windows_device_name_is_set_apart_there_alone() {
    assert_eq!(on_disk("CON", Platform::Windows), "_CON");
    assert_eq!(on_disk("nul.tar.gz", Platform::Windows), "_nul.tar.gz");
    assert_eq!(on_disk("Com1 .txt", Platform::Windows), "_Com1 .txt");
    assert_eq!(on_disk("console.txt", Platform::Windows), "console.txt");
    assert_eq!(on_disk("nul.txt", Platform::Linux), "nul.txt");
}

/// Padding that pushes the real extension out of sight, as phishing does (U+2800: CVE-2024-43461).
#[test]
fn padding_never_hides_the_extension() {
    for padding in
        [" ".repeat(90), "\u{2800}".repeat(26), "\u{3164}".repeat(26), "\u{A0}".repeat(26), "\u{3000}".repeat(26)]
    {
        let name = sanitized(&format!("Books.pdf{padding}.hta")).unwrap();
        assert!(name.chars().count() <= "Books.pdf .hta".chars().count(), "{name:?}");
    }
    // Characters drawn as nothing.
    for hidden in ['\u{AD}', '\u{34F}', '\u{180E}', '\u{FFA0}', '\u{206E}'] {
        assert_eq!(sanitized(&format!("a{hidden}b.pdf")).as_deref(), Some("ab.pdf"), "{hidden:?}");
    }
}

/// A sender's whole path says where the file was, not what it is called.
#[test]
fn a_windows_path_leaves_the_files_own_name() {
    assert_eq!(sanitized(r"C:\Users\bob\report.pdf").as_deref(), Some("report.pdf"));
    assert_eq!(sanitized(r"\\server\scans\report.pdf").as_deref(), Some("report.pdf"));
}
