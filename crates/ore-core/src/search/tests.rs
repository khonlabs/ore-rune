use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::{AccountId, Address, Attachment, Attachments, Flags, Message, MessageId, ThreadId};

fn term(value: &str) -> Term {
    Term::new(value, Field::Any)
}

fn excluded(value: &str, field: Field) -> Term {
    Term { negated: true, ..Term::new(value, field) }
}

fn phrase(value: &str, field: Field) -> Term {
    Term { phrase: true, ..Term::new(value, field) }
}

fn clauses(input: &str) -> Vec<Vec<Term>> {
    SearchQuery::parse(input).clauses
}

#[test]
fn free_text_is_one_group_per_word() {
    let query = SearchQuery::parse("quarterly  report");
    assert_eq!(query.clauses, [[term("quarterly")], [term("report")]]);
    assert!(!query.has_filters());
}

#[test]
fn quotes_keep_a_phrase_together() {
    assert_eq!(clauses(r#"say "hi there""#), [[term("say")], [phrase("hi there", Field::Any)]]);
    // An unclosed quote runs to the end, as it does mid-typing.
    assert_eq!(clauses(r#""hi the"#), [[phrase("hi the", Field::Any)]]);
}

#[test]
fn fields_take_words_or_quoted_phrases() {
    assert_eq!(
        clauses(r#"from:ploy to:"Team Ore" cc:me@x.com subject:budget filename:pdf"#),
        [
            [Term::new("ploy", Field::From)],
            [phrase("Team Ore", Field::To)],
            [Term::new("me@x.com", Field::Cc)],
            [Term::new("budget", Field::Subject)],
            [Term::new("pdf", Field::Filename)],
        ]
    );
}

#[test]
fn me_is_each_address_of_the_persons_own_where_it_says_who() {
    let read = |input: &str| SearchQuery::parse(input).read_by(&["nok@ore.example", "n@home.example"]).clauses;
    let own = |field| vec![phrase("nok@ore.example", field), phrase("n@home.example", field)];
    assert_eq!(read("from:me plan"), [own(Field::From), vec![term("plan")]]);
    assert_eq!(read("to:Me OR from:ploy"), [[own(Field::To), vec![Term::new("ploy", Field::From)]].concat()]);
    let without = |address| vec![Term { negated: true, ..phrase(address, Field::From) }];
    assert_eq!(read("-from:me"), [without("nok@ore.example"), without("n@home.example")]);
    for words in ["me", "subject:me", "from:mega", "from:\"me\""] {
        assert_eq!(read(words), clauses(words), "{words}");
    }
    assert_eq!(SearchQuery::parse("from:me").read_by(&[]).clauses, clauses("from:me"), "nobody to be");
}

#[test]
fn a_leading_dash_excludes() {
    let query = SearchQuery::parse("invoice -newsletter -from:noreply -is:unread e-mail");
    assert_eq!(
        query.clauses,
        [[term("invoice")], [excluded("newsletter", Field::Any)], [excluded("noreply", Field::From)], [term("e-mail")],]
    );
    assert_eq!(query.unread, Some(false));
}

#[test]
fn or_joins_the_terms_beside_it() {
    assert_eq!(clauses("a b OR c d"), vec![vec![term("a")], vec![term("b"), term("c")], vec![term("d")]]);
    assert_eq!(clauses("from:ploy OR from:mint"), [[Term::new("ploy", Field::From), Term::new("mint", Field::From)]]);
    // Lower case is a word; an OR with nothing before it, or before an excluded term, joins nothing.
    assert_eq!(clauses("this or that").len(), 3);
    assert_eq!(clauses("OR plan"), [[term("plan")]]);
    assert_eq!(clauses("a OR -b"), [[term("a")], [excluded("b", Field::Any)]]);
}

#[test]
fn filters_set_flags_and_place() {
    let query = SearchQuery::parse("has:attachment is:starred is:read in:sent");
    assert!(query.clauses.is_empty());
    assert_eq!(query.attachment, Some(true));
    assert_eq!(query.flagged, Some(true));
    assert_eq!(query.unread, Some(false));
    assert_eq!(query.location, Some(Location::Role(MailboxRole::Sent)));
    assert_eq!(SearchQuery::parse("-has:attachment").attachment, Some(false));
    assert_eq!(SearchQuery::parse("in:spam").location, Some(Location::Role(MailboxRole::Junk)));
    assert_eq!(SearchQuery::parse("in:anywhere").location, Some(Location::Anywhere));
    assert_eq!(SearchQuery::parse("is:unflagged").flagged, Some(false));
}

#[test]
fn labels_are_places_too() {
    let label = |name: &str| Some(Location::Label(name.to_owned()));
    assert_eq!(SearchQuery::parse("label:clients").location, label("clients"));
    assert_eq!(SearchQuery::parse(r#"label:"My Projects""#).location, label("My Projects"));
    // Gmail reads a place `in:` doesn't know as a label's name.
    assert_eq!(SearchQuery::parse("in:receipts").location, label("receipts"));
    assert_eq!(SearchQuery::parse("label:inbox").location, Some(Location::Role(MailboxRole::Inbox)));
    assert!(SearchQuery::parse("label:").is_empty());
}

#[test]
fn a_label_is_named_as_gmail_writes_it() {
    let mut mailbox = Mailbox::new(crate::MailboxId(7), AccountId(1), MailboxRole::Custom, "My Projects");
    for typed in ["my-projects", "My Projects", "MY_PROJECTS", " my-projects "] {
        assert!(names(typed, &mailbox), "{typed:?}");
    }
    assert!(!names("projects", &mailbox));
    assert!(!names("", &mailbox));
    mailbox.path = vec!["Work".to_owned(), "My Projects".to_owned()];
    assert!(names("work/my-projects", &mailbox));
    assert!(names("work-my-projects", &mailbox));
    assert!(names("my-projects", &mailbox));
    mailbox.role = MailboxRole::Inbox;
    assert!(!names("my-projects", &mailbox), "a role's mailbox is found by in:, not label:");
}

#[test]
fn dates_keep_what_was_typed() {
    let query = SearchQuery::parse("after:2024/01/31 before:2024-3-1");
    assert_eq!(query.after, Some(DateBound::Day(date(2024, 1, 31))));
    assert_eq!(query.before, Some(DateBound::Day(date(2024, 3, 1))));
    let relative = SearchQuery::parse("newer_than:3d older_than:1y");
    assert_eq!(relative.after, Some(DateBound::Ago(3, Unit::Day)));
    assert_eq!(relative.before, Some(DateBound::Ago(1, Unit::Year)));
    // The same text is the same query whenever it is parsed: relative dates resolve when it runs.
    assert_eq!(SearchQuery::parse("newer_than:2m"), SearchQuery::parse("newer_than:2m"));
}

#[test]
fn date_bounds_resolve_in_the_time_zone() {
    // Bangkok keeps UTC+7 all year.
    let bangkok = TimeZone::fixed(jiff::tz::offset(7));
    let now = date(2026, 10, 24).at(15, 0, 0, 0).to_zoned(bangkok.clone()).unwrap().timestamp();
    // 2024-01-31 00:00 in Bangkok (UTC+7).
    assert_eq!(
        DateBound::Day(date(2024, 1, 31)).resolve(now, &bangkok),
        Some(Timestamp::from_second(1_706_634_000).unwrap())
    );
    let three_days_ago = date(2026, 10, 21).at(15, 0, 0, 0).to_zoned(bangkok.clone()).unwrap().timestamp();
    assert_eq!(DateBound::Ago(3, Unit::Day).resolve(now, &bangkok), Some(three_days_ago));
}

#[test]
fn buddhist_era_years_are_read() {
    assert_eq!(SearchQuery::parse("after:2567/10/01").after, Some(DateBound::Day(date(2024, 10, 1))));
    assert_eq!(SearchQuery::parse("before:2568-1-31").before, Some(DateBound::Day(date(2025, 1, 31))));
    assert_eq!(SearchQuery::parse("after:2399/1/1").after, Some(DateBound::Day(date(2399, 1, 1))));
}

#[test]
fn operators_still_being_typed_set_nothing() {
    for input in ["from:", "before:2024/0", "before:2024/2/30", "in:", "is:", "-", "  ", "newer_than:d"] {
        assert!(SearchQuery::parse(input).is_empty(), "{input:?}");
    }
}

#[test]
fn unknown_operators_are_text() {
    for input in ["re:budget", "10:30", "is:fun"] {
        assert_eq!(clauses(input), [[term(input)]]);
    }
}

#[test]
fn a_server_is_asked_once_the_query_says_enough() {
    assert!(!SearchQuery::parse("in").is_specific_enough_for_server());
    assert!(!SearchQuery::parse("ab -xyz").is_specific_enough_for_server());
    assert!(SearchQuery::parse("inv").is_specific_enough_for_server());
    assert!(SearchQuery::parse("ประชุม").is_specific_enough_for_server());
    assert!(SearchQuery::parse("is:unread").is_specific_enough_for_server());
    assert!(!SearchQuery::parse("ab is:unread").is_specific_enough_for_server());
}

#[test]
fn shown_words_are_the_positive_terms_of_a_field() {
    let query = SearchQuery::parse(r#"from:ploy budget -draft "next week" subject:q4 filename:.xlsx a"#);
    let shown = |field| query.shown_words(field).iter().map(|word| word.text().to_owned()).collect::<Vec<_>>();
    assert_eq!(shown(Field::From), ["ploy", "budget", "next week"]);
    assert_eq!(shown(Field::Subject), ["budget", "next week", "q4"]);
    assert_eq!(shown(Field::Filename), ["budget", "next week", ".xlsx"]);
}

#[test]
fn words_are_marked_where_they_are_found_and_no_further() {
    let marked = |input: &str, field, text: &str| -> Vec<String> {
        let words = SearchQuery::parse(input).shown_words(field);
        word_ranges(&words, text).into_iter().map(|range| text[range].to_owned()).collect()
    };
    assert_eq!(marked("plan", Field::Any, "Plans explained"), ["Plan"], "a word being typed");
    assert_eq!(marked(r#""next week""#, Field::Any, "Next weekend or next week"), ["next week"], "a phrase, whole");
    assert_eq!(marked("filename:4021", Field::Filename, "IMG4021.jpg"), ["4021"], "a file, by any part of its name");
}

/// Mail that says nothing of the file it carries.
fn with_quotation() -> Message {
    Message {
        subject: "Please see attached".to_owned(),
        preview: String::new(),
        attachments: vec![Attachment {
            name: "ใบเสนอราคา_Siam-Cement_2026.pdf".to_owned(),
            mime_type: "application/pdf".to_owned(),
            size: 14 << 20,
            ..Attachment::default()
        }]
        .into(),
        ..message()
    }
}

#[test]
fn words_find_mail_by_what_its_files_are_called() {
    let m = with_quotation();
    for input in
        ["filename:ใบเสนอราคา", "ใบเสนอราคา", "siam-cement", "attached siam", "ใบเสนอราคา_Siam-Cement_2026.pdf"]
    {
        assert!(finds(input, &m, Some("")), "{input:?} should find it");
    }
    for input in ["ement", "attached -siam", "subject:siam"] {
        assert!(!finds(input, &m, Some("")), "{input:?} should not");
    }
}

#[test]
fn a_picture_a_page_shows_is_no_file_to_find_it_by() {
    let mut m = with_quotation();
    let picture = Attachment { name: "logo.png".to_owned(), inline: true, ..Attachment::default() };
    m.attachments = vec![picture].into();
    assert!(!finds("logo", &m, Some("")));
}

#[test]
fn folding_ignores_case_accents_and_spacing_but_keeps_thai_marks() {
    assert_eq!(fold("Café  CRÈME\n brûlée"), "cafe creme brulee");
    assert_eq!(fold("ที่นี่"), "ที่นี่");
    assert_ne!(fold("ที่"), fold("ที"));
}

#[test]
fn words_match_from_where_they_start() {
    let words = |w: &[&str]| w.iter().map(|w| Needle::new(w, Reach::Prefix).unwrap()).collect::<Vec<_>>();
    let text = "Plans for the explanation";
    assert_eq!(word_ranges(&words(&["plan"]), text), vec![0..4]);
    // Ranges are of the original text, accents and all.
    let text = "Le café crème";
    assert_eq!(&text[word_ranges(&words(&["creme"]), text)[0].clone()], "crème");
    // Thai matches inside words; overlapping matches merge.
    let text = "การประชุมทีม";
    let ranges = word_ranges(&words(&["ประชุม", "ชุมทีม"]), text);
    assert_eq!(ranges.len(), 1);
    assert_eq!(&text[ranges[0].clone()], "ประชุมทีม");
}

fn message() -> Message {
    Message {
        id: MessageId(1),
        account: AccountId(1),
        thread: ThreadId(1),
        mailboxes: [].into(),
        from: Address::new("Ploy Srisuk", "ploy@ore.example").into(),
        to: [Address::new("Nok", "nok@ore.example")].into(),
        cc: [Address::new("Mika", "mika@ore.example")].into(),
        bcc: [].into(),
        reply_to: [].into(),
        subject: "Q4 budget, revised".to_owned(),
        preview: "Numbers for the planning meeting".to_owned(),
        received: Timestamp::from_second(1_796_428_800).unwrap(),
        flags: Flags::SEEN,
        message_id: None,
        in_reply_to: None,
        references: [].into(),
        thread_hint: None,
        size: None,
        attachments: vec![Attachment {
            name: "Budget-Q4.xlsx".to_owned(),
            mime_type: "application/vnd.ms-excel".to_owned(),
            ..Attachment::default()
        }]
        .into(),
        list_id: None,
        category: crate::Category::Primary,
    }
}

/// Whether `input` finds `message`, whose body says `body`; its preview stands in for one it
/// hasn't got, as an index of bodies holds it.
fn finds(input: &str, message: &Message, body: Option<&str>) -> bool {
    let now = Timestamp::from_second(1_796_428_800 + 3_600).unwrap();
    let mut bodies = BodyTexts::default();
    bodies.insert(message.id, body.unwrap_or(&message.preview));
    SearchQuery::parse(input).matcher(now, &TimeZone::UTC).matches(message, &bodies)
}

#[test]
fn terms_match_their_fields() {
    let mut m = message();
    m.bcc = [Address::new("Tao", "tao@ore.example")].into();
    for input in [
        "budget",
        "BUDG",
        "from:ploy",
        "from:ore.example",
        "to:mika",
        "cc:mika",
        "bcc:tao",
        "subject:q4",
        "filename:q4.xls",
        "plann",
        r#""q4 budget""#,
        "nok@ore.example",
    ] {
        assert!(finds(input, &m, None), "{input:?} should find it");
    }
    for input in [
        "udget",
        "from:nok",
        "cc:nok",
        "bcc:nok",
        "bcc:mika",
        "subject:planning",
        "filename:pdf",
        r#""budget q4""#,
        "meeting2",
    ] {
        assert!(!finds(input, &m, None), "{input:?} should not find it");
    }
}

#[test]
fn groups_and_exclusions_combine() {
    let m = message();
    assert!(finds("budget OR invoice", &m, None));
    assert!(!finds("budget invoice", &m, None));
    assert!(!finds("budget -revised", &m, None));
    // An excluded word stands for itself: leaving out "plan" keeps "planning".
    assert!(finds("budget -plan", &m, None));
    assert!(!finds("-filename:xlsx", &m, None));
}

#[test]
fn a_one_letter_word_beside_longer_ones_is_still_being_typed() {
    let m = message();
    assert!(finds("budget z", &m, None));
    assert!(!finds("z", &m, None));
    assert!(finds("q4 budget", &m, None));
}

#[test]
fn a_query_narrows_the_one_it_was_typed_on_from_where_it_can_find_no_more() {
    let narrows = |earlier: &str, typed: &str| SearchQuery::parse(typed).narrows(&SearchQuery::parse(earlier));
    for (earlier, typed) in [
        ("bu", "budget"),
        ("budget", "budget rev"),
        ("budget r", "budget re"),
        ("budget", "\"budget review\""),
        ("plan OR budget", "plan"),
        ("from:pl", "from:ploy"),
        ("filename:port", "filename:report"),
        ("ชุม", "ประชุม"),
        ("budget -plan", "budget review -plan"),
        ("budget", "budget is:unread has:attachment"),
        ("budget after:2026/01/31", "budget after:2026/01/31 larger:5M"),
    ] {
        assert!(narrows(earlier, typed), "{earlier:?} → {typed:?}");
    }
    for (earlier, typed, why) in [
        ("b", "bu", "a letter alone is a word of its own"),
        ("bu", "du", "another word"),
        ("budget -pla", "budget -plan", "less is left out"),
        ("\"plan\"", "\"plans\"", "in quotes, a word is whole"),
        ("plan", "plan OR budget", "either will do"),
        ("plan", "from:plan", "found in another place"),
        ("budget is:unread", "budget", "read mail too"),
        ("budget", "budget in:trash", "it looks elsewhere"),
        ("larger:5", "larger:5M", "another size"),
        ("plan older_than:1d", "plan older_than:1d budget", "mail grows old meanwhile"),
    ] {
        assert!(!narrows(earlier, typed), "{earlier:?} → {typed:?}: {why}");
    }
}

#[test]
fn the_body_is_searched_once_fetched() {
    let m = message();
    assert!(!finds("spreadsheet", &m, None));
    assert!(finds("spreadsheet", &m, Some("The spreadsheet is attached.")));
    assert!(finds("ประชุม", &m, Some("สรุปการประชุมงบประมาณ")));
}

#[test]
fn filters_narrow_by_flags_files_and_dates() {
    let mut m = message();
    assert!(finds("is:read has:attachment", &m, None));
    assert!(!finds("is:unread", &m, None));
    assert!(!finds("is:flagged", &m, None));
    m.flags = Flags::FLAGGED;
    assert!(finds("is:unread is:starred", &m, None));
    assert!(finds("after:2026/12/05 before:2026/12/06", &m, None));
    assert!(!finds("before:2026/12/05", &m, None));
    assert!(finds("newer_than:1d", &m, None));
    assert!(!finds("older_than:1d", &m, None));
    for unit in ["d", "m", "y"] {
        assert!(finds(&format!("newer_than:{}{unit}", i32::MAX), &m, None), "since before any time there is");
    }
    m.attachments = Attachments::default();
    assert!(finds("-has:attachment", &m, None));
}

/// Folding as it is defined, a character at a time, every character decomposed.
fn fold_char_by_char(text: &str) -> String {
    let nfd = icu_normalizer::DecomposingNormalizerBorrowed::new_nfd();
    let mut folded = String::new();
    let mut after_space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            if !after_space {
                folded.push(' ');
            }
            after_space = true;
            continue;
        }
        after_space = false;
        for d in nfd.normalize_iter(std::iter::once(c)).filter(|d| !('\u{0300}'..='\u{036F}').contains(d)) {
            folded.extend(d.to_lowercase());
        }
    }
    folded
}

#[test]
fn text_already_decomposed_folds_as_if_each_character_were_decomposed() {
    for text in [
        "Café CAFÉ cafe\u{301}",
        "Ǆemal İstanbul ﬁne Ångström",
        "วาระการประชุม ผู้ถือหุ้น ปู่ ปู่",
        "한국어 日本語 Ελληνικά ΣΊΣΥΦΟΣ",
        "tab\tand  spaces\u{2003}em, é\u{323}\u{302}",
        "",
    ] {
        assert_eq!(fold(text), fold_char_by_char(text), "{text:?}");
    }
    let thai: String = ('\u{0E00}'..='\u{0E7F}').collect();
    assert_eq!(fold_char_by_char(&thai), thai, "Thai folds to itself");
}

#[test]
fn sizes_read_as_gmail_writes_them() {
    let sizes = |input: &str| {
        let query = SearchQuery::parse(input);
        (query.larger, query.smaller)
    };
    assert_eq!(sizes("larger:5M"), (Some(5 << 20), None));
    assert_eq!(sizes("size:2000"), (Some(2000), None));
    assert_eq!(sizes("smaller:200k"), (None, Some(200 << 10)));
    assert_eq!(sizes("larger:1gb smaller:2G"), (Some(1 << 30), Some(2 << 30)));
    // Left out: no more than 1 KB is fewer than 1,025 bytes; at least 10 is more than 9.
    assert_eq!(sizes("-larger:1K"), (None, Some(1025)));
    assert_eq!(sizes("-smaller:10"), (Some(9), None));
    assert_eq!(sizes("-smaller:0"), (None, None));
    for input in ["larger:", "larger:5X", "smaller:M", "larger:99999999999999999999"] {
        assert_eq!(sizes(input), (None, None), "{input:?}");
    }
    assert!(SearchQuery::parse("larger:5M").is_specific_enough_for_server());
}

#[test]
fn a_size_asked_finds_mail_whose_size_is_known() {
    let now = Timestamp::from_second(1_796_428_800 + 3_600).unwrap();
    let matcher = |input: &str| SearchQuery::parse(input).matcher(now, &TimeZone::UTC);
    let mut m = message();
    let bodies = BodyTexts::default();
    assert!(!matcher("larger:1K").matches(&m, &bodies), "a size not known is no size asked for");
    assert!(matcher("larger:1K").admits(&m), "but a server that found it weighed it");
    m.size = Some(4_096);
    for (input, found) in [("larger:1K", true), ("larger:4K", false), ("smaller:5K", true), ("smaller:4K", false)] {
        assert_eq!(matcher(input).matches(&m, &bodies), found, "{input:?}");
        assert_eq!(matcher(input).admits(&m), found, "{input:?}");
    }
    assert!(matcher("budget").matches(&m, &bodies));
}

#[test]
fn mail_of_no_known_size_is_at_least_as_large_as_its_files() {
    let m = with_quotation();
    assert_eq!(m.size, None);
    for (input, found) in [
        ("larger:10M", true),
        ("larger:14M", false),
        ("smaller:20M", false),
        ("larger:10M smaller:20M", false),
        ("larger:10M siam", true),
    ] {
        assert_eq!(finds(input, &m, None), found, "{input:?}");
    }
}

#[test]
fn categories_are_asked_for_by_name_left_out_and_put_together() {
    use crate::Category::{Forums, Primary, Promotions, Social, Updates};
    let wanted = |input: &str| SearchQuery::parse(input).categories.map(|c| c.iter().collect::<Vec<_>>());
    assert_eq!(wanted("category:promotions"), Some(vec![Promotions]));
    assert_eq!(wanted("CATEGORY:Social invoice"), Some(vec![Social]));
    assert_eq!(wanted("-category:promotions"), Some(vec![Primary, Social, Updates, Forums]));
    assert_eq!(wanted("category:social OR category:updates"), Some(vec![Social, Updates]));
    assert_eq!(wanted("-category:social -category:updates"), Some(vec![Primary, Promotions, Forums]));
    assert_eq!(wanted("category:social category:updates"), Some(Vec::new()), "no mail is in two");
    assert_eq!(wanted("category:social OR -category:updates"), Some(vec![Primary, Promotions, Social, Forums]));
    assert_eq!(wanted("category:social OR invoice"), Some(vec![Social]), "a filter holds beside words");
    assert_eq!(clauses("category:social OR invoice"), [[term("invoice")]]);
    assert_eq!(wanted("invoice"), None);

    let query = SearchQuery::parse("category:social OR category:updates invoice OR receipt");
    assert_eq!(query.clauses, [[term("invoice"), term("receipt")]], "each OR joins its own kind");
    assert!(SearchQuery::parse("category:").is_empty(), "still being typed");
    assert_eq!(clauses("category:purchases"), [[term("category:purchases")]], "no category of Ore's");
    assert_eq!(clauses(r#""category:social""#), [[phrase("category:social", Field::Any)]]);
}

#[test]
fn importance_muting_and_snoozing_are_asked_for_as_gmail_asks() {
    let query = SearchQuery::parse("is:important -is:muted in:snoozed");
    assert!(query.clauses.is_empty());
    assert_eq!((query.important, query.muted), (Some(true), Some(false)));
    assert_eq!(query.location, Some(Location::Snoozed));
    assert_eq!(SearchQuery::parse("in:important").location, Some(Location::Role(MailboxRole::Important)));
    for input in ["-is:important", "is:muted", "category:primary", "list:rust"] {
        assert!(SearchQuery::parse(input).is_specific_enough_for_server(), "{input:?} says enough");
    }
}

#[test]
fn a_mailing_list_is_found_by_its_name_or_its_address() {
    let mut m = message();
    assert!(!finds("list:rust", &m, None), "it came through none");
    assert!(finds("-list:rust", &m, None));
    m.list_id = Some("Rust Users <rust-users.lists.example>".into());
    for input in
        ["list:rust-users@lists.example", "list:rust-users.lists.example", "list:users", r#"list:"rust users""#]
    {
        assert!(finds(input, &m, None), "{input:?} should find it");
    }
    for input in ["list:python", "-list:rust-users@lists.example", "rust"] {
        assert!(!finds(input, &m, None), "{input:?} should not find it");
    }
}
