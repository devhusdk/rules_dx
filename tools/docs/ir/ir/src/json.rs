use core::error::Error;
use core::fmt;

use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum JsonProblem {
    Missing,
    NonStringItem,
    NotBoolean,
    NotList,
    NotNumber,
    NotString,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct JsonError {
    pub at: String,
    pub key: String,
    pub problem: JsonProblem,
}

impl JsonError {
    fn new(at: &str, key: &str, problem: JsonProblem) -> Self {
        Self {
            at: at.to_owned(),
            key: key.to_owned(),
            problem,
        }
    }
}

impl fmt::Display for JsonError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            ref at,
            ref key,
            ref problem,
        } = *self;
        match *problem {
            JsonProblem::Missing => write!(f, "{at} has no '{key}'"),
            JsonProblem::NotString => write!(f, "{at} '{key}' is not a string"),
            JsonProblem::NotNumber => write!(f, "{at} '{key}' is not a number"),
            JsonProblem::NotBoolean => write!(f, "{at} '{key}' is not a boolean"),
            JsonProblem::NotList => write!(f, "{at} '{key}' is not a list"),
            JsonProblem::NonStringItem => write!(f, "{at} '{key}' holds a non-string"),
        }
    }
}

impl Error for JsonError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    #[inline]
    fn description(&self) -> &'static str {
        "description() is deprecated; use Display"
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        None
    }
}

impl From<JsonError> for String {
    #[inline]
    fn from(error: JsonError) -> Self {
        error.to_string()
    }
}

#[inline]
pub fn field<'obj>(
    object: &'obj Map<String, Value>,
    key: &str,
    at: &str,
) -> Result<&'obj Value, JsonError> {
    object
        .get(key)
        .ok_or_else(|| JsonError::new(at, key, JsonProblem::Missing))
}

#[inline]
pub fn string(object: &Map<String, Value>, key: &str, at: &str) -> Result<String, JsonError> {
    field(object, key, at)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| JsonError::new(at, key, JsonProblem::NotString))
}

#[inline]
pub fn number(object: &Map<String, Value>, key: &str, at: &str) -> Result<u64, JsonError> {
    field(object, key, at)?
        .as_u64()
        .ok_or_else(|| JsonError::new(at, key, JsonProblem::NotNumber))
}

#[inline]
pub fn boolean(object: &Map<String, Value>, key: &str, at: &str) -> Result<bool, JsonError> {
    field(object, key, at)?
        .as_bool()
        .ok_or_else(|| JsonError::new(at, key, JsonProblem::NotBoolean))
}

#[inline]
pub fn array<'obj>(
    object: &'obj Map<String, Value>,
    key: &str,
    at: &str,
) -> Result<&'obj Vec<Value>, JsonError> {
    field(object, key, at)?
        .as_array()
        .ok_or_else(|| JsonError::new(at, key, JsonProblem::NotList))
}

#[inline]
pub fn strings(object: &Map<String, Value>, key: &str, at: &str) -> Result<Vec<String>, JsonError> {
    array(object, key, at)?
        .iter()
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| JsonError::new(at, key, JsonProblem::NonStringItem))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn object() -> Map<String, Value> {
        match json!({"s": "a", "n": 3, "b": true, "l": ["x", "y"], "m": [1]}) {
            Value::Object(map) => map,
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Array(_) => Map::new(),
        }
    }

    fn rejected<T>(result: Result<T, JsonError>) -> (JsonProblem, String)
    where
        T: fmt::Debug,
    {
        let error = result.expect_err("rejected");
        (error.problem, error.to_string())
    }

    #[test]
    fn reads_each_type() {
        let obj = object();
        assert_eq!(string(&obj, "s", "T"), Ok("a".to_owned()));
        assert_eq!(number(&obj, "n", "T"), Ok(3));
        assert_eq!(boolean(&obj, "b", "T"), Ok(true));
        assert_eq!(
            strings(&obj, "l", "T"),
            Ok(vec!["x".to_owned(), "y".to_owned()])
        );
        assert_eq!(array(&obj, "m", "T"), Ok(&vec![json!(1i32)]));
    }

    #[test]
    fn reports_missing_key() {
        assert_eq!(
            rejected(field(&object(), "zz", "T")),
            (JsonProblem::Missing, "T has no 'zz'".to_owned())
        );
        assert_eq!(
            rejected(array(&object(), "zz", "T")),
            (JsonProblem::Missing, "T has no 'zz'".to_owned())
        );
    }

    #[test]
    fn reports_wrong_types() {
        let obj = object();
        assert_eq!(
            rejected(string(&obj, "n", "T")),
            (JsonProblem::NotString, "T 'n' is not a string".to_owned())
        );
        assert_eq!(
            rejected(number(&obj, "s", "T")),
            (JsonProblem::NotNumber, "T 's' is not a number".to_owned())
        );
        assert_eq!(
            rejected(boolean(&obj, "s", "T")),
            (JsonProblem::NotBoolean, "T 's' is not a boolean".to_owned())
        );
        assert_eq!(
            rejected(array(&obj, "s", "T")),
            (JsonProblem::NotList, "T 's' is not a list".to_owned())
        );
        assert_eq!(
            rejected(strings(&obj, "s", "T")),
            (JsonProblem::NotList, "T 's' is not a list".to_owned())
        );
        assert_eq!(
            rejected(strings(&obj, "m", "T")),
            (
                JsonProblem::NonStringItem,
                "T 'm' holds a non-string".to_owned()
            )
        );
    }

    #[test]
    fn string_error_keeps_the_text() {
        let text: String = field(&object(), "zz", "T")
            .map(|_| ())
            .map_err(String::from)
            .unwrap_err();
        assert_eq!(text, "T has no 'zz'");
    }
}
