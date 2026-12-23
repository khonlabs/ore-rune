use super::*;

#[test]
fn items_are_counted_in_numbers_letters_and_numerals() {
    assert_eq!(marker(Marker::Decimal, 12), "12.");
    assert_eq!(marker(Marker::LowerLetter, 1), "a.");
    assert_eq!(marker(Marker::UpperLetter, 26), "Z.");
    assert_eq!(marker(Marker::LowerLetter, 28), "ab.");
    assert_eq!(marker(Marker::LowerRoman, 4), "iv.");
    assert_eq!(marker(Marker::UpperRoman, 1994), "MCMXCIV.");
    assert_eq!(marker(Marker::UpperRoman, 0), "0.");
    assert_eq!(marker(Marker::Nothing, 3), "");
}

#[test]
fn an_item_that_says_its_number_is_counted_on_from() {
    let item = |number| Item { number, ..Item::default() };
    let list = List {
        kind: ListKind::Numbers { start: 3 },
        items: vec![item(None), item(Some(10)), item(None)],
        ..List::default()
    };
    assert_eq!(markers(&list, 0).collect::<Vec<_>>(), ["3.", "10.", "11."]);
}

#[test]
fn a_list_in_a_list_has_another_dot() {
    let list = List { items: vec![Item::default()], ..List::default() };
    let first = |depth| markers(&list, depth).next();
    assert_eq!([first(0), first(1), first(2), first(3)].map(Option::unwrap_or_default), ["•", "◦", "▪", "▪"]);
}
