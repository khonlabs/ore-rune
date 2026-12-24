use ore_core::document::ColorScheme;

use super::*;

fn element<'t>(name: &'t str, classes: &[&'t str], id: Option<&'t str>) -> Element<'t> {
    Element::named(name, id, classes.to_vec())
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
    let none = VecDeque::new();
    let ancestors: Vec<Ancestor<'_>> =
        ancestors.iter().map(|element| Ancestor { element, closed_children: &none }).collect();
    sheet
        .view(Window::wide(scheme))
        .matching(element, &none, &ancestors, &mut Budget::default())
        .expect("within the budget")
        .element
        .into_iter()
        .flatten()
        .filter(|declaration| &*declaration.property == property)
        .map(|declaration| declaration.value.to_string())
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
fn a_selector_may_name_what_is_beside_an_element_around() {
    let mut sheet = Sheet::default();
    sheet.add(Media::ALL, "u + .body td { margin: 0 } .top ~ div > td { padding: 4px } .top td { margin: 9px }");
    let (page, body, td) = (element("body", &[], None), element("div", &["body"], None), element("td", &[], None));
    let (none, beside) = (VecDeque::new(), VecDeque::from([element("p", &["top"], None), element("u", &[], None)]));
    let around =
        [Ancestor { element: &page, closed_children: &beside }, Ancestor { element: &body, closed_children: &none }];
    let matched = sheet.view(Window::wide(ColorScheme::Light)).matching(&td, &none, &around, &mut Budget::default());
    let declared = matched.expect("within the budget").element.concat();
    let said: Vec<_> = declared.iter().map(|declaration| (&*declaration.property, &*declaration.value)).collect();
    assert_eq!(said, [("margin", "0"), ("padding", "4px")], "`u` and `.top` aren't around the cell");
}

#[test]
fn a_name_may_escape_its_characters() {
    let mut sheet = Sheet::default();
    sheet.add(Media::ALL, r".sm\:w-full { width: 100% } .\33 col > p { width: 33% } .a\.b { width: 1px }");
    let of = |class: &str| values(&sheet, "width", &element("td", &[class], None), &[]);
    assert_eq!((of("sm:w-full"), of("a.b")), (vec!["100%".to_owned()], vec!["1px".to_owned()]));
    assert_eq!(values(&sheet, "width", &element("p", &[], None), &[&element("div", &["3col"], None)]), ["33%"]);
}

#[test]
fn what_a_mail_reader_cant_match_is_left_out() {
    let mut sheet = Sheet::default();
    sheet.add(
        Media::ALL,
        "/* a comment */ <!-- @media (max-width: 600px) { p { color: red } } @import url(x.css); \
         p:hover { color: red } p::first-line { color: red } [dir] p { color: red } p, a:link { color: teal } \
         p, p:nonsense { color: red } -->",
    );
    let p = element("p", &[], None);
    assert_eq!(values(&sheet, "color", &p, &[]), ["teal"], "a list with one that isn't a selector is none");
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
    assert_eq!(values(&unclosed, "color", &element("p", &[], None), &[]), ["red"], "a block ends with its sheet");
}

#[test]
fn a_page_that_spends_its_matching_budget_matches_no_more() {
    let mut sheet = Sheet::default();
    sheet.add(Media::ALL, ".a .b { color: red }");
    let (a, b) = (element("div", &["a"], None), element("p", &["b"], None));
    let none = VecDeque::new();
    let around = [Ancestor { element: &a, closed_children: &none }];
    let view = sheet.view(Window::wide(ColorScheme::Light));
    let matched = view.matching(&b, &none, &around, &mut Budget::default());
    assert!(matched.is_some_and(|matched| matched.element.len() == 1));
    for mut left in [Budget { tests: 1, ..Budget::default() }, Budget { bytes: 7, ..Budget::default() }] {
        assert_eq!(view.matching(&b, &none, &around, &mut left), None, "out of budget, the sheet is given up");
    }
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
         @supports (display: lunch) { p { color: red } } @supports (display: grid) { p { top: 0 } } \
         @layer base { p { left: 0 } } p { border: 0 }",
    );
    let p = element("p", &[], None);
    assert_eq!(values_in(ColorScheme::Dark, &sheet, "color", &p, &[]), ["white"]);
    assert!(values_in(ColorScheme::Light, &sheet, "color", &p, &[]).is_empty());
    assert_eq!(values_in(ColorScheme::Light, &sheet, "margin", &p, &[]), ["0"]);
    assert_eq!(values_in(ColorScheme::Dark, &sheet, "padding", &p, &[]), ["4px"]);
    assert_eq!(values(&sheet, "border", &p, &[]), ["0"], "the rules after every at-rule are read");
    let read = |property| values(&sheet, property, &p, &[]);
    assert_eq!((read("top"), read("left")), (vec!["0".to_owned()], vec!["0".to_owned()]), "what Ore reads applies");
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
fn the_widths_a_sheet_tells_windows_apart_at_say_how_many_rules_do() {
    let mut sheet = Sheet::default();
    sheet.add(
        Media::ALL,
        "p { margin: 0 } @media (max-width: 600px) { p { color: red } td, th { color: red } } \
         @media (min-width: 480px) { p { color: blue } }",
    );
    let mut widths: Vec<(f32, usize)> = sheet.widths().into_iter().map(|(width, uses)| (width.get(), uses)).collect();
    widths.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(widths, [(480.0, 1), (600.0 + 1.0 / 64.0, 3)]);
}

#[test]
fn what_a_sheet_writes_beside_an_element_is_apart_from_what_styles_it() {
    let mut sheet = Sheet::default();
    sheet.add(Media::ALL, ".new::before { content: 'New' } .new:after { content: '!' } .new { color: red }");
    let view = sheet.view(Window::wide(ColorScheme::Light));
    let new = element("span", &["new"], None);
    let matched = view.matching(&new, &VecDeque::new(), &[], &mut Budget::default()).expect("within the budget");
    let first = |rules: &[&[Declaration]]| rules.iter().map(|rule| rule[0].value.to_string()).collect::<Vec<_>>();
    assert_eq!((first(&matched.element), first(&matched.before)), (vec!["red".to_owned()], vec!["'New'".to_owned()]));
    assert_eq!(first(&matched.after), ["'!'"]);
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
    let td_right = Element { attributes: &[("align".into(), "RIGHT".into())], ..element("td", &[], None) };
    let tr_entry = Ancestor { element: &tr2, closed_children: &VecDeque::new() };
    let table_closed = VecDeque::from([tr1]);
    let table_el = element("table", &[], None);
    let table_entry = Ancestor { element: &table_el, closed_children: &table_closed };
    let view = sheet.view(Window::wide(ColorScheme::Light));
    let around = [table_entry, tr_entry];
    let matched_td = view.matching(&td_right, &VecDeque::new(), &around, &mut Budget::default()).unwrap();
    let props: Vec<(&str, &str)> =
        matched_td.element.iter().flat_map(|d| d.iter()).map(|d| (&*d.property, &*d.value)).collect();
    assert!(props.contains(&("border-top", "1px solid #eee")), "{props:?}");
    assert!(props.contains(&("text-align", "right")), "{props:?}");
    assert!(props.contains(&("background", "#fafafa")), "{props:?}");

    let a_el = element("div", &["a"], None);
    let mid_el = element("span", &[], None);
    let b_el = element("div", &["b"], None);
    let sibs = VecDeque::from([a_el, mid_el]);
    assert_eq!(
        view.matching(&b_el, &sibs, &[], &mut Budget::default())
            .unwrap()
            .element
            .into_iter()
            .flatten()
            .map(|d| &*d.value)
            .collect::<Vec<_>>(),
        ["navy"]
    );

    let col =
        Element { attributes: &[("class".into(), "box col-6".into())], ..element("div", &["box", "col-6"], None) };
    assert_eq!(values(&sheet, "padding", &col, &[]), ["8px"]);

    let li1 = Element { child_index: 1, child_count: 2, ..element("li", &[], None) };
    let li2 = Element { child_index: 2, child_count: 2, ..element("li", &["skip"], None) };
    assert_eq!(values(&sheet, "font-weight", &li1, &[]), ["bold"]);
    assert_eq!(values(&sheet, "color", &li1, &[]), ["green"]);
    assert_eq!(values(&sheet, "margin-bottom", &li2, &[]), ["0"]);
    assert!(values(&sheet, "color", &li2, &[]).is_empty());
}
