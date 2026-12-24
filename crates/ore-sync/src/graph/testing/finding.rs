//! (Tests only.) KQL, as far as Ore writes it, and what it finds: words and phrases in a message's
//! sender, subject and body, and nowhere else; the properties Ore names (`from:`, `to:`, `cc:`,
//! `recipients:`, `subject:`, `attachment:`, `hasAttachments:`); the days mail came from and before (`received>=`,
//! `received<`, in UTC), and was sent before (`sent<`); groups in brackets; terms all of which find a message (`AND`, or nothing
//! between), any of which do (`OR`), and those left out (`NOT`).

use ore_core::{Address, TimeZone};
use ore_mime::message::{HeaderSummary, ParsedMessage};
use ore_mime::part;

use super::Kept;

/// A KQL query, read.
#[derive(Debug)]
enum Node {
    /// `property:value`, or just a value (property empty).
    Term {
        property: String,
        value: String,
    },
    All(Vec<Node>),
    Any(Vec<Node>),
    Not(Box<Node>),
}

/// Whether `kql` finds `kept`.
pub(super) fn finds(kql: &str, kept: &Kept) -> bool {
    let tokens = tokens(kql);
    let mut at = 0;
    let node = any(&tokens, &mut at);
    assert_eq!(at, tokens.len(), "KQL Graph wouldn't read: {kql}");
    matches(&node, kept)
}

/// `kql` in tokens: brackets, and words, a quoted phrase in one with what comes before it.
fn tokens(kql: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in kql.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                word.push(c);
            }
            ' ' | '(' | ')' if !quoted => {
                if !word.is_empty() {
                    tokens.push(std::mem::take(&mut word));
                }
                if c != ' ' {
                    tokens.push(c.to_string());
                }
            }
            c => word.push(c),
        }
    }
    assert!(!quoted, "a quote left open: {kql}");
    if !word.is_empty() {
        tokens.push(word);
    }
    tokens
}

/// Terms any of which find a message, up to a closing bracket or the end.
fn any(tokens: &[String], at: &mut usize) -> Node {
    let mut nodes = vec![all(tokens, at)];
    while tokens.get(*at).is_some_and(|token| token == "OR") {
        *at += 1;
        nodes.push(all(tokens, at));
    }
    if nodes.len() == 1 { nodes.pop().unwrap() } else { Node::Any(nodes) }
}

/// Terms all of which find a message, up to an `OR`, a closing bracket or the end.
fn all(tokens: &[String], at: &mut usize) -> Node {
    let mut nodes = Vec::new();
    while let Some(token) = tokens.get(*at) {
        match token.as_str() {
            "OR" | ")" => break,
            "AND" => *at += 1,
            "NOT" => {
                *at += 1;
                assert!(!nodes.is_empty(), "NOT with nothing before it");
                nodes.push(Node::Not(Box::new(unit(tokens, at))));
            }
            _ => nodes.push(unit(tokens, at)),
        }
    }
    assert!(!nodes.is_empty(), "an empty group");
    Node::All(nodes)
}

fn unit(tokens: &[String], at: &mut usize) -> Node {
    let token = &tokens[*at];
    *at += 1;
    if token == "(" {
        let node = any(tokens, at);
        assert_eq!(tokens.get(*at).map(String::as_str), Some(")"), "a bracket left open");
        *at += 1;
        return node;
    }
    let unquote = |value: &str| value.trim_matches('"').to_owned();
    for bound in ["received>=", "received<", "sent<"] {
        if let Some(day) = token.strip_prefix(bound) {
            return Node::Term { property: bound.to_owned(), value: day.to_owned() };
        }
    }
    match token.split_once(':') {
        Some((property, value)) if property.chars().all(|c| c.is_ascii_alphabetic()) => {
            Node::Term { property: property.to_ascii_lowercase(), value: unquote(value) }
        }
        _ => Node::Term { property: String::new(), value: unquote(token) },
    }
}

fn matches(node: &Node, kept: &Kept) -> bool {
    match node {
        Node::All(nodes) => nodes.iter().all(|node| matches(node, kept)),
        Node::Any(nodes) => nodes.iter().any(|node| matches(node, kept)),
        Node::Not(node) => !matches(node, kept),
        Node::Term { property, value } => found(property, value, kept),
    }
}

fn found(property: &str, value: &str, kept: &Kept) -> bool {
    let summary = HeaderSummary::of_message(&kept.source);
    let holds = |text: &str| text.to_lowercase().contains(&value.to_lowercase());
    let names = |addresses: &[Address]| addresses.iter().any(|a| holds(&a.name) || holds(&a.email));
    let day = |day: &str| {
        let date: jiff::civil::Date = day.parse().expect("a day KQL reads");
        date.to_zoned(TimeZone::UTC).unwrap().timestamp()
    };
    let root = part::parse(&kept.source);
    let mut files =
        root.leaves().into_iter().filter_map(|leaf| leaf.sent_filename().map(str::to_owned)).collect::<Vec<_>>();
    files.extend(kept.files.iter().map(|file| file.name.clone()));
    match property {
        "received>=" => kept.received >= day(value),
        "received<" => kept.received < day(value),
        "sent<" => kept.sent() < day(value),
        "hasattachments" => value.parse::<bool>().expect("true or false") == !files.is_empty(),
        "from" => names(&summary.from),
        "to" => names(&summary.to),
        "cc" => names(&summary.cc),
        "recipients" => names(&summary.to) || names(&summary.cc),
        "subject" => holds(&summary.subject),
        "attachment" => files.iter().any(|file| holds(file)),
        "" => {
            let says = ParsedMessage::parse(&kept.source).content().body.plain;
            names(&summary.from) || holds(&summary.subject) || holds(&says)
        }
        property => panic!("a property Ore doesn't write: {property}"),
    }
}
