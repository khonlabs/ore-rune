//! (Tests only.) What Google says may be asked of Gmail: the methods Ore asks, as the document Google
//! describes the API in has them (`api.json`, which `scripts/gmail-api.sh` writes), and the limits its
//! pages tell only in words. The Gmail in memory holds every request to them, and gives of its answer
//! what the request asked for and no more, so that nothing Google would turn down, or leave out,
//! passes a test.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use ore_net::Method;
use serde::Deserialize;
use serde_json::Value;

use crate::web::testing::Query;

const ROOT: &str = "https://gmail.googleapis.com/";

/// The most of what a list holds at once (`maxResults`).
const MOST_LISTED: usize = 500;
/// The most messages `batchModify` changes (`ids`).
const MOST_CHANGED: usize = 1000;
/// The most labels one change puts on, and the most it takes off.
const MOST_LABELS: usize = 100;

static API: LazyLock<Api> = LazyLock::new(|| serde_json::from_str(include_str!("api.json")).unwrap());

#[derive(Deserialize)]
struct Api {
    methods: Vec<Described>,
    schemas: BTreeMap<String, BTreeMap<String, Kind>>,
}

/// A method, as Google describes it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Described {
    id: String,
    http_method: String,
    path: String,
    query: BTreeMap<String, Parameter>,
    request: Option<String>,
    response: Option<String>,
    scopes: Vec<String>,
    upload: Option<Uploading>,
}

#[derive(Deserialize)]
struct Parameter {
    #[serde(rename = "type")]
    kind: String,
    format: Option<String>,
    #[serde(rename = "enum", default)]
    one_of: Vec<String>,
    #[serde(default)]
    repeated: bool,
    #[serde(default)]
    required: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Uploading {
    protocols: Vec<String>,
    /// How large the largest message it takes is, in bytes.
    max_size: String,
}

/// What a value is.
#[derive(Deserialize)]
#[serde(untagged)]
enum Kind {
    /// A type of JSON, or what a schema names.
    One(String),
    /// A list of the one kind here.
    Each(Vec<Kind>),
}

/// A request Google lets be asked.
pub(super) struct Asked {
    method: &'static Described,
    fields: Fields,
}

impl Asked {
    /// The request with `method` for `url`, carrying `body`, or what Google would say against it.
    pub fn of(method: Method, url: &str, content_type: Option<&str>, body: &[u8]) -> Result<Self, String> {
        let (path, query) = Query::split(url.strip_prefix(ROOT).ok_or("it goes elsewhere")?);
        let (path, is_upload) = path.strip_prefix("upload/").map_or((path, false), |path| (path, true));
        let verb = format!("{method:?}").to_uppercase();
        let method = API
            .methods
            .iter()
            .find(|described| described.http_method == verb && described.is_at(path))
            .ok_or("there is no such method, or `scripts/gmail-api.sh` doesn't name it")?;
        let protocol = method.upload.as_ref().filter(|_| is_upload).map(|upload| &upload.protocols);
        let is_uploaded =
            protocol.is_some_and(|protocols| protocols.iter().any(|p| query.get("uploadType") == Some(p)));
        if is_upload != is_uploaded {
            return Err("it takes no such upload".to_owned());
        }
        method.takes(query.pairs().filter(|(name, _)| !(is_upload && *name == "uploadType")))?;
        method.takes_body(content_type, body)?;
        let fields = query.get("fields").map_or(Ok(Fields::default()), Fields::of)?;
        if let (Some(response), false) = (&method.response, fields.0.is_empty()) {
            fields.are_in(response)?;
        }
        Ok(Self { method, fields })
    }

    /// How large the largest message is that the upload it opens takes, in bytes.
    pub fn largest(&self) -> usize {
        self.method.upload.as_ref().and_then(|upload| upload.max_size.parse().ok()).unwrap_or(0)
    }

    /// What it is given of `answer`, all there is to say: the fields it asked for, and nothing at all, not
    /// so much as `{}`, where `answer` has none of them. Panics where `answer` isn't what Google says the
    /// method answers.
    pub fn given(&self, answer: Option<Value>) -> Option<Value> {
        let fits = match (&answer, &self.method.response) {
            (Some(answer), Some(response)) => fits(answer, response),
            (None, None) => Ok(()),
            _ => Err("it answers all or nothing".to_owned()),
        };
        fits.unwrap_or_else(|why| panic!("{} doesn't answer so: {why}", self.method.id));
        let mut answer = answer?;
        self.fields.keep(&mut answer);
        answer.as_object().is_none_or(|fields| !fields.is_empty()).then_some(answer)
    }
}

impl Described {
    /// Whether `path` is one of its addresses.
    fn is_at(&self, path: &str) -> bool {
        let (template, path) = (self.path.split('/'), path.split('/'));
        template.clone().count() == path.clone().count()
            && template.zip(path).all(|(named, asked)| named == asked || named.starts_with('{') && !asked.is_empty())
    }

    /// Whether its query may say `pairs`.
    fn takes<'a>(&self, pairs: impl Iterator<Item = (&'a str, &'a str)>) -> Result<(), String> {
        let mut said: Vec<&str> = Vec::new();
        for (name, value) in pairs.filter(|(name, _)| *name != "fields") {
            let parameter = self.query.get(name).ok_or_else(|| format!("it takes no {name}"))?;
            if said.contains(&name) && !parameter.repeated {
                return Err(format!("{name} is said twice"));
            }
            said.push(name);
            let fits = match (parameter.kind.as_str(), parameter.format.as_deref()) {
                ("integer", _) => value.parse().is_ok_and(|n: usize| name != "maxResults" || n <= MOST_LISTED),
                ("boolean", _) => matches!(value, "true" | "false"),
                (_, Some("uint64")) => value.parse::<u64>().is_ok(),
                _ => parameter.one_of.is_empty() || parameter.one_of.iter().any(|one| one == value),
            };
            if !fits {
                return Err(format!("{name} is never {value}"));
            }
        }
        match self.query.iter().find(|(name, parameter)| parameter.required && !said.contains(&name.as_str())) {
            Some((name, _)) => Err(format!("{name} is left out")),
            None => Ok(()),
        }
    }

    /// Whether it may be asked with `body`.
    fn takes_body(&self, content_type: Option<&str>, body: &[u8]) -> Result<(), String> {
        let Some(request) = &self.request else {
            return if body.is_empty() { Ok(()) } else { Err("it takes nothing".to_owned()) };
        };
        if !content_type.is_some_and(|kind| kind.starts_with("application/json")) {
            return Err(format!("it takes JSON, not {content_type:?}"));
        }
        let body: Value = serde_json::from_slice(body).map_err(|error| error.to_string())?;
        fits(&body, request)?;
        for (name, most) in [("ids", MOST_CHANGED), ("addLabelIds", MOST_LABELS), ("removeLabelIds", MOST_LABELS)] {
            if body[name].as_array().is_some_and(|named| named.len() > most) {
                return Err(format!("{name} are more than {most}"));
            }
        }
        Ok(())
    }
}

/// Whether `value` is what `kind`, a type of JSON or a schema, says.
fn fits(value: &Value, kind: &str) -> Result<(), String> {
    let fits = match kind {
        "string" => value.is_string(),
        "integer" => value.is_u64() || value.is_i64(),
        "boolean" => value.is_boolean(),
        schema => {
            let fields = value.as_object().ok_or_else(|| format!("{value} is no {schema}"))?;
            return fields.iter().try_for_each(|(name, value)| match (named(schema, name)?, value) {
                (Kind::One(kind), value) => fits(value, kind),
                (Kind::Each(kinds), Value::Array(values)) => values.iter().try_for_each(|value| match &kinds[..] {
                    [Kind::One(kind)] => fits(value, kind),
                    _ => Err(format!("{name} is a list of lists")),
                }),
                (Kind::Each(_), value) => Err(format!("{name} is a list, not {value}")),
            });
        }
    };
    if fits { Ok(()) } else { Err(format!("{value} is no {kind}")) }
}

/// What the field `name` of `schema` is.
fn named(schema: &str, name: &str) -> Result<&'static Kind, String> {
    API.schemas.get(schema).and_then(|fields| fields.get(name)).ok_or_else(|| format!("{schema} has no {name}"))
}

/// Which fields a request asks for of its answer, each with those of its own: all when it names none
/// (<https://developers.google.com/workspace/gmail/api/guides/performance#partial>).
#[derive(Debug, Default, PartialEq, Eq)]
struct Fields(BTreeMap<String, Fields>);

impl Fields {
    /// Those `written` names: `id,payload(headers,body/size)`.
    fn of(written: &str) -> Result<Self, String> {
        let mut rest = written;
        let fields = Self::read(&mut rest)?;
        if rest.is_empty() { Ok(fields) } else { Err(format!("fields end in {rest}")) }
    }

    /// Those at the start of `rest`, up to its end or the bracket that closes them.
    fn read(rest: &mut &str) -> Result<Self, String> {
        let mut fields = BTreeMap::new();
        loop {
            let end = rest.find(|c: char| !c.is_alphanumeric()).unwrap_or(rest.len());
            let (name, after) = rest.split_at(end);
            if name.is_empty() {
                return Err(format!("no field is named {rest:?}"));
            }
            let mut own = Self::default();
            *rest = after;
            if let Some(after) = rest.strip_prefix('/') {
                *rest = after;
                own = Self::read_one(rest)?;
            } else if let Some(after) = rest.strip_prefix('(') {
                *rest = after;
                own = Self::read(rest)?;
                *rest = rest.strip_prefix(')').ok_or("a bracket is left open")?;
            }
            fields.insert(name.to_owned(), own);
            match rest.strip_prefix(',') {
                Some(after) => *rest = after,
                None => return Ok(Self(fields)),
            }
        }
    }

    /// The one field at the start of `rest`, a step further into what the one before it names.
    fn read_one(rest: &mut &str) -> Result<Self, String> {
        let mut depth = 0;
        let end = rest.find(|c| {
            depth += i32::from(c == '(') - i32::from(c == ')');
            depth < 0 || depth == 0 && c == ','
        });
        let (mut one, after) = rest.split_at(end.unwrap_or(rest.len()));
        *rest = after;
        Self::read(&mut one)
    }

    /// Whether `schema` has them.
    fn are_in(&self, schema: &str) -> Result<(), String> {
        self.0.iter().try_for_each(|(name, own)| match named(schema, name)? {
            _ if own.0.is_empty() => Ok(()),
            Kind::One(kind) => own.are_in(kind),
            Kind::Each(kinds) => match &kinds[..] {
                [Kind::One(kind)] => own.are_in(kind),
                _ => Err(format!("{name} is a list of lists")),
            },
        })
    }

    /// Leaves of `value` only these.
    fn keep(&self, value: &mut Value) {
        if self.0.is_empty() {
            return;
        }
        match value {
            Value::Array(values) => values.iter_mut().for_each(|value| self.keep(value)),
            Value::Object(fields) => {
                fields.retain(|name, _| self.0.contains_key(name));
                fields.iter_mut().for_each(|(name, value)| self.0[name].keep(value));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
