//! A record kept in the preferences file as one JSON object of named fields, as `rune::prefs`
//! encodes each value: the shape an earlier Ore wrote through serde, so a file it left reads back.

use rune::prefs::{FromPrefsValue, ToPrefsValue};
use rune::rune_json::Value;

/// An object of `fields`, each by its name.
pub(crate) fn object<const N: usize>(fields: [(&str, &dyn ToPrefsValue); N]) -> Result<Value, String> {
    let fields = fields.into_iter().map(|(name, value)| Ok((name.to_owned(), value.to_prefs_value()?)));
    fields.collect::<Result<Vec<_>, String>>().map(Value::Object)
}

/// Field `name` of `object`, read back; none when it is missing or another shape.
pub(crate) fn field<T: FromPrefsValue>(object: &Value, name: &str) -> Option<T> {
    T::from_prefs_value(object.get(name)?)
}

/// Optional field `name` of `object`: none when it is missing, null or another shape.
pub(crate) fn optional<T: FromPrefsValue>(object: &Value, name: &str) -> Option<T> {
    field::<Option<T>>(object, name).flatten()
}
