use super::*;

fn element(name: &str, classes: &[&str], id: Option<&str>) -> Element {
    Element {
        name: name.to_owned(),
        id: id.map(str::to_owned),
        classes: classes.iter().map(|class| (*class).to_owned()).collect(),
        ..Element::default()
    }
}

/// The values `property` takes from the rules `element` matches, in the order they apply, in a
/// light reading.
fn values(sheet: &Sheet, property: &str, element: &Element, ancestors: &[&Element]) -> Vec<String> {
    values_in(ColorScheme::Light, sheet, property, element, ancestors)
}

/// The values `property` takes from the rules `element` matches in `scheme`.
fn values_in(
    scheme: ColorScheme,
    sheet: &Sheet,
    property: &str,
    element: &Element,
    ancestors: &[&Element],
) -> Vec<String> {
    sheet
        .matching(element, ancestors, scheme, &mut Budget::default())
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
    sheet.add(Media::ALL, "#hero { color: green } .card p { color: red } p { color: blue } .card p { color: navy }");
    let card = element("div", &["card"], None);
    let p = element("p", &[], None);
    assert_eq!(values(&sheet, "color", &p, &[&card]), ["blue", "red", "navy"]);
    let hero = element("p", &[], Some("hero"));
    assert_eq!(values(&sheet, "color", &hero, &[&card]), ["blue", "red", "navy", "green"]);
}

#[test]
fn descendant_and_child_selectors_look_up_the_tree() {
    let mut sheet = Sheet::default();
    sheet.add(Media::ALL, "table > tr > td.x { padding: 4px } body td { margin: 0 }");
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
        Media::ALL,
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
    sheet.add(Media::ALL, &".a .a .a .a .a .a .a .a .a .a { color: red } ".repeat(10_000));
    let a = element("div", &["a"], None);
    let ancestors: Vec<&Element> = std::iter::repeat_n(&a, 32).collect();
    assert!(values(&sheet, "color", &a, &ancestors).len() <= MAX_RULES);
    let mut unclosed = Sheet::default();
    unclosed.add(Media::ALL, "p { color: red");
    assert!(unclosed.is_empty());
}

#[test]
fn a_page_that_spends_its_matching_budget_matches_no_more() {
    let mut sheet = Sheet::default();
    sheet.add(Media::ALL, ".a .b { color: red }");
    let (a, b) = (element("div", &["a"], None), element("p", &["b"], None));
    let mut budget = Budget::default();
    let light = ColorScheme::Light;
    assert!(sheet.matching(&b, &[&a], light, &mut budget).is_some_and(|matched| matched.len() == 1));
    let mut spent = Budget(1);
    assert_eq!(sheet.matching(&b, &[&a], light, &mut spent), None, "out of budget, the sheet is given up");
}

#[test]
fn only_the_nearest_ancestors_are_looked_through() {
    let mut sheet = Sheet::default();
    sheet.add(Media::ALL, ".far p { color: red } .near p { color: blue }");
    let (far, near, div) = (element("div", &["far"], None), element("div", &["near"], None), element("div", &[], None));
    let mut ancestors = vec![&far];
    ancestors.extend(std::iter::repeat_n(&div, MAX_ANCESTORS));
    ancestors.push(&near);
    assert_eq!(values(&sheet, "color", &element("p", &[], None), &ancestors), ["blue"]);
}

#[test]
fn a_dark_theme_the_page_gives_itself_applies_to_its_dark_reading() {
    let mut sheet = Sheet::default();
    sheet.add(
        Media::ALL,
        ".card { color: #202124 } \
         @media (prefers-color-scheme: dark) { .card { color: #e8eaed !important } } \
         @media screen and (prefers-color-scheme: light) { .card { color: #3c4043 } }",
    );
    let card = element("div", &["card"], None);
    assert_eq!(values_in(ColorScheme::Light, &sheet, "color", &card, &[]), ["#202124", "#3c4043"]);
    assert_eq!(values_in(ColorScheme::Dark, &sheet, "color", &card, &[]), ["#202124", "#e8eaed"]);
}

#[test]
fn media_inside_media_apply_where_both_hold() {
    let mut sheet = Sheet::default();
    sheet.add(
        Media::ALL,
        "@media screen { @media (prefers-color-scheme: dark) { p { color: white } } p { margin: 0 } } \
         @media (prefers-color-scheme: dark) { @media (max-width: 600px) { p { color: red } } } \
         @MEDIA(prefers-color-scheme:dark){p{padding:4px}} @media print { p { color: black } } @media; \
         @supports (display: grid) { p { color: red } } p { border: 0 }",
    );
    let p = element("p", &[], None);
    assert_eq!(values_in(ColorScheme::Dark, &sheet, "color", &p, &[]), ["white"]);
    assert!(values_in(ColorScheme::Light, &sheet, "color", &p, &[]).is_empty());
    assert_eq!(values_in(ColorScheme::Light, &sheet, "margin", &p, &[]), ["0"]);
    assert_eq!(values_in(ColorScheme::Dark, &sheet, "padding", &p, &[]), ["4px"]);
    assert_eq!(values(&sheet, "border", &p, &[]), ["0"], "the rules after every at-rule are read");
}

#[test]
fn media_nested_past_any_pages_need_are_left_out() {
    let open = "@media screen { ".repeat(MAX_MEDIA_NESTING + 1);
    let close = "} ".repeat(MAX_MEDIA_NESTING + 1);
    let mut sheet = Sheet::default();
    sheet.add(Media::ALL, &format!("{open} p {{ color: red }} {close} p {{ margin: 0 }}"));
    let p = element("p", &[], None);
    assert!(values(&sheet, "color", &p, &[]).is_empty());
    assert_eq!(values(&sheet, "margin", &p, &[]), ["0"]);
    let mut crafted = Sheet::default();
    crafted.add(Media::ALL, &"@media screen{".repeat(100_000));
    assert!(crafted.is_empty());
}

#[test]
fn root_matches_the_pages_root_element() {
    let mut sheet = Sheet::default();
    sheet.add(Media::ALL, ":root { color-scheme: light dark } html { color-scheme: light } p:root { color: red }");
    let root = Element { root: true, ..element("html", &[], None) };
    assert_eq!(values(&sheet, "color-scheme", &root, &[]), ["light", "light dark"], ":root is a class's weight");
    assert!(values(&sheet, "color", &element("p", &[], None), &[]).is_empty());
    assert_eq!(values(&sheet, "color-scheme", &element("html", &[], None), &[]), ["light"], "a stray <html>");
}

#[test]
fn attribute_structural_sibling_and_negation_selectors_match_as_css_specifies() {
    let mut sheet = Sheet::default();
    sheet.add(
        Media::ALL,
        "tr + tr td { border-top: 1px solid #eee } \
         .a ~ .b { color: navy } \
         td[align=\"right\" i] { text-align: right } \
         div[class*=\"col-\"] { padding: 8px } \
         li:first-child { font-weight: bold } \
         li:last-child { margin-bottom: 0 } \
         tr:nth-child(even) td { background: #fafafa } \
         li:nth-child(2n+1):not(.skip) { color: green }",
    );
    let tr1 = Element { child_index: 1, child_count: 2, type_index: 1, type_count: 2, ..element("tr", &[], None) };
    let tr2 = Element { child_index: 2, child_count: 2, type_index: 2, type_count: 2, ..element("tr", &[], None) };
    let td_right = Element { attributes: vec![("align".into(), "RIGHT".into())], ..element("td", &[], None) };
    let tr_entry = Ancestor { element: &tr2, closed_children: &VecDeque::new() };
    let mut table_closed = VecDeque::new();
    table_closed.push_back(Rc::new(tr1.clone()));
    let table_el = element("table", &[], None);
    let table_entry = Ancestor { element: &table_el, closed_children: &table_closed };
    let matched_td = sheet
        .matching_with_siblings(
            &td_right,
            &VecDeque::new(),
            &[table_entry, tr_entry],
            ColorScheme::Light,
            &mut Budget::default(),
        )
        .unwrap();
    let props: Vec<(&str, &str)> =
        matched_td.iter().flat_map(|d| d.iter()).map(|d| (d.property.as_str(), d.value.as_str())).collect();
    assert!(props.contains(&("border-top", "1px solid #eee")), "{props:?}");
    assert!(props.contains(&("text-align", "right")), "{props:?}");
    assert!(props.contains(&("background", "#fafafa")), "{props:?}");

    let a_el = element("div", &["a"], None);
    let mid_el = element("span", &[], None);
    let b_el = element("div", &["b"], None);
    let mut sibs = VecDeque::new();
    sibs.push_back(Rc::new(a_el));
    sibs.push_back(Rc::new(mid_el));
    assert_eq!(
        sheet
            .matching_with_siblings(&b_el, &sibs, &[], ColorScheme::Light, &mut Budget::default())
            .unwrap()
            .into_iter()
            .flatten()
            .map(|d| d.value.as_str())
            .collect::<Vec<_>>(),
        ["navy"]
    );

    let col =
        Element { attributes: vec![("class".into(), "box col-6".into())], ..element("div", &["box", "col-6"], None) };
    assert_eq!(values(&sheet, "padding", &col, &[]), ["8px"]);

    let li1 = Element { child_index: 1, child_count: 2, ..element("li", &[], None) };
    let li2 = Element { child_index: 2, child_count: 2, ..element("li", &["skip"], None) };
    assert_eq!(values(&sheet, "font-weight", &li1, &[]), ["bold"]);
    assert_eq!(values(&sheet, "color", &li1, &[]), ["green"]);
    assert_eq!(values(&sheet, "margin-bottom", &li2, &[]), ["0"]);
    assert!(values(&sheet, "color", &li2, &[]).is_empty());
}
