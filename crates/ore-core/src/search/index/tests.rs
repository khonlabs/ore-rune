use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::*;
use crate::SearchQuery;

/// The needles `input` looks for in bodies.
fn needles(input: &str) -> Vec<Needle> {
    let now = Timestamp::from_second(1_796_428_800).unwrap();
    SearchQuery::parse(input).matcher(now, &TimeZone::UTC).body_needles().cloned().collect()
}

/// Asserts that the last needle `input` looks for in bodies is looked up as `expected`.
fn looks_up(input: &str, expected: Lookup<'_>) {
    let needle = needles(input).pop().expect("a needle");
    assert_eq!(needle.lookup(), expected, "{input:?}");
}

/// What an index answers for `lookup` in `text`, by the rules each kind of lookup states.
fn index_answers(lookup: &Lookup<'_>, text: &IndexText) -> bool {
    let words: Vec<&str> = text.words.split(' ').filter(|w| !w.is_empty()).collect();
    match lookup {
        Lookup::Word { word, whole } => words.iter().any(|w| if *whole { w == word } else { w.starts_with(word) }),
        Lookup::Thai(run) => text.thai.contains(run),
        Lookup::Words(needed) if needed.is_empty() => true,
        Lookup::Words(needed) => words.windows(needed.len()).any(|run| {
            let (last, rest) = needed.split_last().unwrap();
            run[..rest.len()] == *rest && run[rest.len()].starts_with(last)
        }),
        Lookup::ThaiRuns(runs) => runs.iter().all(|run| text.thai.contains(run)),
    }
}

#[test]
fn a_text_is_held_as_its_folded_words_and_its_thai() {
    let indexed = IndexText::of("Café, the PLANS —\n วาระการประชุม 10 โมง");
    assert_eq!(indexed.words, "cafe the plans วาระการประชุม 10 โมง");
    assert_eq!(indexed.thai, "วาระการประชุม โมง");
    assert_eq!(IndexText::of("No Thai here").thai, "");
}

#[test]
fn each_needle_is_looked_up_the_way_that_finds_it() {
    looks_up("Plan", Lookup::Word { word: "plan", whole: false });
    looks_up("budget -plan", Lookup::Word { word: "plan", whole: true });
    looks_up(r#""Q4, budget""#, Lookup::Words(vec!["q4", "budget"]));
    looks_up("ประชุม", Lookup::Thai("ประชุม"));
    looks_up("ไป", Lookup::Thai("ไป"));
    looks_up("ประชุม2", Lookup::ThaiRuns(vec!["ประชุม"]));
    looks_up(r#""ไป ประชุม""#, Lookup::ThaiRuns(vec!["ไป", "ประชุม"]));
}

/// An index answers exactly where it says it does, and never leaves out a text that holds the
/// needle where it only narrows: the texts it narrows to are then checked one by one.
#[test]
fn an_index_finds_every_text_that_holds_the_needle() {
    let texts = [
        "The Q4 budget is attached.",
        "q4, budget revised",
        "Planning the explanation",
        "Café au lait, a plan",
        "วาระการประชุมงบประมาณ ครั้งที่ 2",
        "นัดประชุม2ครั้ง ไปประชุมพรุ่งนี้",
        "ไป ประชุม เลย",
        "#hashtag and e-mail",
        "",
    ];
    let queries = [
        "plan",
        "plans",
        "budget -plan",
        r#""q4 budget""#,
        r#""q4, budget""#,
        "cafe",
        "ประชุม",
        "ไป",
        "ประชุม2",
        r#""ไป ประชุม""#,
        r#""e-mail""#,
        r##""#hashtag""##,
        "e",
    ];
    for input in queries {
        for needle in needles(input) {
            let lookup = needle.lookup();
            let exact = matches!(lookup, Lookup::Word { .. } | Lookup::Thai(_));
            for text in texts {
                let (holds, answered) = (needle.is_in(text), index_answers(&lookup, &IndexText::of(text)));
                if exact {
                    assert_eq!(answered, holds, "{input:?} in {text:?}");
                } else {
                    assert!(answered || !holds, "{input:?} in {text:?}: left out");
                }
            }
        }
    }
}
