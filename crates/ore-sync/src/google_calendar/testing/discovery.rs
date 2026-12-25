//! What Google Calendar's API is, as its discovery document says
//! (<https://calendar-json.googleapis.com/$discovery/rest?version=v3>): `discovery.json` holds of it
//! the methods Ore asks by, with the parameters each takes, and the resources they take that aren't
//! read-only, each by its type alone.

use std::sync::LazyLock;

use ore_net::{Method, Request};
use serde_json::Value;

use super::HOST;
use crate::web::testing::Query;

static API: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("discovery.json")).unwrap());

/// Panics where `request` isn't one the API has: a method, a parameter or a field it doesn't know,
/// or a value of another type than it says.
pub(super) fn holds(request: &Request) {
    let asked = request.url.strip_prefix(HOST).and_then(|rest| rest.strip_prefix('/')).expect("the API's address");
    let (path, given) = Query::split(asked);
    let is_asked =
        |method: &&Value| method["httpMethod"] == name(request.method) && is_at(method["path"].as_str().unwrap(), path);
    let method = API["methods"].as_array().unwrap().iter().find(is_asked);
    let method = method.unwrap_or_else(|| panic!("no method for {:?} {path}", request.method));

    let parameters = method["parameters"].as_object().unwrap();
    for (name, value) in given.pairs() {
        let takes = parameters.get(name).unwrap_or_else(|| panic!("{path} takes no {name}"));
        let value = match takes["type"].as_str().unwrap() {
            "string" => value.into(),
            _ => serde_json::from_str(value).expect(name),
        };
        fits(takes, &value, name);
    }
    for (name, _) in parameters.iter().filter(|(_, takes)| takes["required"] == true) {
        assert!(given.get(name).is_some(), "{path} needs {name}");
    }
    match method.get("request") {
        Some(takes) => fits(takes, &serde_json::from_slice(&request.body).unwrap(), "body"),
        None => assert!(request.body.is_empty(), "{path} takes no body"),
    }
}

fn name(method: Method) -> &'static str {
    match method {
        Method::Get => "GET",
        Method::Post => "POST",
        Method::Put => "PUT",
        Method::Patch => "PATCH",
        Method::Delete => "DELETE",
    }
}

/// Whether `path` is where `template`, a method's path with its parameters in braces, says.
fn is_at(template: &str, path: &str) -> bool {
    let (template, path): (Vec<_>, Vec<_>) = (template.split('/').collect(), path.split('/').collect());
    template.len() == path.len()
        && template
            .iter()
            .zip(path)
            .all(|(part, given)| if part.starts_with('{') { !given.is_empty() } else { *part == given })
}

/// Panics where `value`, at `place`, isn't what `schema` says. Nothing (`null`) is a value of every
/// type: it takes away what was there.
fn fits(schema: &Value, value: &Value, place: &str) {
    let schema = schema.get("$ref").map_or(schema, |name| &API["schemas"][name.as_str().unwrap()]);
    let is_right = match (schema["type"].as_str().unwrap(), value) {
        (_, Value::Null) if place != "body" => true,
        ("object", Value::Object(fields)) => {
            for (name, value) in fields {
                let place = format!("{place}.{name}");
                let field = schema["properties"].get(name).or_else(|| schema.get("additionalProperties"));
                fits(field.unwrap_or_else(|| panic!("no field to write at {place}")), value, &place);
            }
            true
        }
        ("array", Value::Array(items)) => {
            items.iter().for_each(|item| fits(&schema["items"], item, place));
            true
        }
        ("string", Value::String(_)) => {
            schema.get("enum").is_none_or(|names| names.as_array().unwrap().contains(value))
        }
        ("integer", Value::Number(number)) => number.as_i64().is_some_and(|number| {
            schema["minimum"].as_i64().is_none_or(|least| number >= least)
                && schema["maximum"].as_i64().is_none_or(|most| number <= most)
        }),
        ("boolean", Value::Bool(_)) | ("any", _) => true,
        _ => false,
    };
    assert!(is_right, "{value} at {place} isn’t what the API takes");
}
