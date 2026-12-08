use super::*;

fn element(name: &str, classes: &[&str], id: Option<&str>) -> Element {
    Element {
        name: name.to_owned(),
        id: id.map(str::to_owned),
        classes: classes.iter().map(|class| (*class).to_owned()).collect(),
        link: false,
    }
}

/// The values `property` takes from the rules `element` matches, in the order they apply.
fn values(sheet: &Sheet, property: &str, element: &Element, ancestors: &[&Element]) -> Vec<String> {
    sheet
        .matching(element, ancestors, &mut Budget::default())
        .expect("within the budget")
        .into_iter()
        .flatten()
        .filter(|declaration| declaration.property == property)
        .map(|declaration| declaration.value.clone())
        .collect()
}

#[test]
fn rules_apply_by_specificity_then_order() {
    let mut sheet = Sheet::default();
    sheet.add("#hero { color: green } .card p { color: red } p { color: blue } .card p { color: navy }");
    let card = element("div", &["card"], None);
    let p = element("p", &[], None);
    assert_eq!(values(&sheet, "color", &p, &[&card]), ["blue", "red", "navy"]);
    let hero = element("p", &[], Some("hero"));
    assert_eq!(values(&sheet, "color", &hero, &[&card]), ["blue", "red", "navy", "green"]);
}

#[test]
fn descendant_and_child_selectors_look_up_the_tree() {
    let mut sheet = Sheet::default();
    sheet.add("table > tr > td.x { padding: 4px } body td { margin: 0 }");
    let (body, table, tr) = (element("body", &[], None), element("table", &[], None), element("tr", &[], None));
    let td = element("td", &["x"], None);
    assert_eq!(values(&sheet, "padding", &td, &[&body, &table, &tr]), ["4px"]);
    assert_eq!(values(&sheet, "margin", &td, &[&body, &table, &tr]), ["0"]);
    let tbody = element("tbody", &[], None);
    assert!(values(&sheet, "padding", &td, &[&table, &tbody, &tr]).is_empty(), "the tr isn't right inside the table");
}

#[test]
fn what_a_mail_reader_cant_match_is_left_out() {
    let mut sheet = Sheet::default();
    sheet.add(
        "/* a comment */ <!-- @media (max-width: 600px) { p { color: red } } @import url(x.css); \
         p:hover { color: red } p::before { color: red } [dir] p { color: red } p, a:link { color: teal } -->",
    );
    let p = element("p", &[], None);
    assert_eq!(values(&sheet, "color", &p, &[]), ["teal"], "one selector of a list stands on its own");
    let link = Element { link: true, ..element("a", &[], None) };
    assert_eq!(values(&sheet, "color", &link, &[]), ["teal"]);
    assert!(values(&sheet, "color", &element("a", &[], None), &[]).is_empty(), "an a without an address");
}

#[test]
fn hostile_sheets_stay_small_and_quick() {
    let mut sheet = Sheet::default();
    sheet.add(&".a .a .a .a .a .a .a .a .a .a { color: red } ".repeat(10_000));
    let a = element("div", &["a"], None);
    let ancestors: Vec<&Element> = std::iter::repeat_n(&a, 32).collect();
    assert!(values(&sheet, "color", &a, &ancestors).len() <= MAX_RULES);
    let mut unclosed = Sheet::default();
    unclosed.add("p { color: red");
    assert!(unclosed.is_empty());
}

#[test]
fn a_page_that_spends_its_matching_budget_matches_no_more() {
    let mut sheet = Sheet::default();
    sheet.add(".a .b { color: red }");
    let (a, b) = (element("div", &["a"], None), element("p", &["b"], None));
    let mut budget = Budget::default();
    assert!(sheet.matching(&b, &[&a], &mut budget).is_some_and(|matched| matched.len() == 1));
    let mut spent = Budget(1);
    assert_eq!(sheet.matching(&b, &[&a], &mut spent), None, "out of budget, the sheet is given up");
}

#[test]
fn only_the_nearest_ancestors_are_looked_through() {
    let mut sheet = Sheet::default();
    sheet.add(".far p { color: red } .near p { color: blue }");
    let (far, near, div) = (element("div", &["far"], None), element("div", &["near"], None), element("div", &[], None));
    let mut ancestors = vec![&far];
    ancestors.extend(std::iter::repeat_n(&div, MAX_ANCESTORS));
    ancestors.push(&near);
    assert_eq!(values(&sheet, "color", &element("p", &[], None), &ancestors), ["blue"]);
}
