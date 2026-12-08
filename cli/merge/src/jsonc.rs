use jsonc_parser::ParseOptions;
use jsonc_parser::cst::{CstInputValue, CstObject, CstObjectProp, CstRootNode, ObjectPropName};
use serde_json::Value;

use crate::Error;

/// UTF-8 byte order mark.
const BOM: &str = "\u{feff}";

/// Append missing.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn append_missing(text: &str, path: &[&str], value: &Value) -> Result<String, Error> {
    edit(text, true, |root| {
        let (last, parents) = path.split_last().ok_or_else(|| wrong_type(&[]))?;
        let object = walk(root.clone(), parents)?;
        let array = match last_prop(&object, last) {
            None => object.array_value_or_set(last),
            Some(prop) => prop
                .value()
                .and_then(|node| node.as_array())
                .ok_or_else(|| wrong_type(path))?,
        };
        let present = array
            .elements()
            .iter()
            .any(|node| node.to_serde_value().as_ref() == Some(value));
        if !present {
            let _unused = array.append(input(value.clone()));
        }
        Ok(())
    })
}

/// Applies an edit to the root object and returns the new text.
fn edit(
    text: &str,
    create: bool,
    apply: impl FnOnce(&CstObject) -> Result<(), Error>,
) -> Result<String, Error> {
    let (bom, body) = match text.strip_prefix(BOM) {
        Some(rest) => (BOM, rest),
        None => ("", text),
    };
    if body.trim().is_empty() {
        if !create {
            return Ok(text.to_owned());
        }
        let root = CstRootNode::parse("{}", &ParseOptions::default())
            .map_err(|error| Error::Jsonc(error.to_string()))?;
        let object = root.object_value_or_set();
        apply(&object)?;
        let mut out = format!("{bom}{root}");
        out.push('\n');
        return Ok(out);
    }
    let root = CstRootNode::parse(body, &ParseOptions::default())
        .map_err(|error| Error::Jsonc(error.to_string()))?;
    let object = if root.value().is_none() {
        if !create {
            return Ok(text.to_owned());
        }
        root.object_value_or_set()
    } else {
        root.object_value().ok_or_else(|| wrong_type(&[]))?
    };
    apply(&object)?;
    Ok(format!("{bom}{root}"))
}

/// Converts a JSON value to a CST input value.
fn input(value: Value) -> CstInputValue {
    match value {
        Value::Null => CstInputValue::Null,
        Value::Bool(flag) => CstInputValue::Bool(flag),
        Value::Number(number) => CstInputValue::Number(number.to_string()),
        Value::String(text) => CstInputValue::String(text),
        Value::Array(items) => CstInputValue::Array(items.into_iter().map(input).collect()),
        Value::Object(map) => CstInputValue::Object(
            map.into_iter()
                .map(|(key, item)| (key, input(item)))
                .collect(),
        ),
    }
}

/// Last property with the given name.
fn last_prop(object: &CstObject, name: &str) -> Option<CstObjectProp> {
    named_props(object, name).pop()
}

/// Properties with the given name.
fn named_props(object: &CstObject, name: &str) -> Vec<CstObjectProp> {
    let mut props = object.properties();
    props.retain(|prop| prop.decoded_name().as_deref() == Some(name));
    props
}

/// Parse.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse(text: &str) -> Result<Value, Error> {
    let body = text.strip_prefix(BOM).unwrap_or(text);
    let root = CstRootNode::parse(body, &ParseOptions::default())
        .map_err(|error| Error::Jsonc(error.to_string()))?;
    Ok(root
        .value()
        .and_then(|node| node.to_serde_value())
        .unwrap_or(Value::Null))
}

/// Remove array values.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn remove_array_values(text: &str, path: &[&str], values: &[Value]) -> Result<String, Error> {
    edit(text, false, |root| {
        let Some((last, parents)) = path.split_last() else {
            return Ok(());
        };
        let array = walk_existing(root.clone(), parents)
            .and_then(|object| last_prop(&object, last))
            .and_then(|prop| prop.value())
            .and_then(|node| node.as_array());
        for node in array.into_iter().flat_map(|found| found.elements()) {
            if node
                .to_serde_value()
                .is_some_and(|value| values.contains(&value))
            {
                node.remove();
            }
        }
        Ok(())
    })
}

/// Remove keys.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn remove_keys(text: &str, paths: &[&[&str]]) -> Result<String, Error> {
    edit(text, false, |root| {
        for path in paths {
            let Some((last, parents)) = path.split_last() else {
                continue;
            };
            if let Some(object) = walk_existing(root.clone(), parents) {
                for prop in named_props(&object, last) {
                    prop.remove();
                }
            }
        }
        Ok(())
    })
}

/// Rename key.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn rename_key(
    text: &str,
    parents: &[&str],
    matches: impl Fn(&str) -> bool,
    new_name: &str,
) -> Result<String, Error> {
    edit(text, false, |root| {
        let Some(object) = walk_existing(root.clone(), parents) else {
            return Ok(());
        };
        let found = object.properties().into_iter().find(|prop| {
            prop.decoded_name()
                .is_some_and(|name| name != new_name && matches(&name))
        });
        if let Some(prop) = found {
            if object.get(new_name).is_some() {
                return Ok(());
            }
            let quoted = serde_json::to_string(new_name).unwrap_or_default();
            match prop.name() {
                Some(ObjectPropName::String(name)) => name.set_raw_value(quoted),
                Some(ObjectPropName::Word(name)) => name.set_raw_value(quoted),
                None => {}
            }
        }
        Ok(())
    })
}

/// Set keys.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn set_keys(text: &str, edits: &[(&[&str], Value)]) -> Result<String, Error> {
    edit(text, true, |root| {
        for entry in edits {
            let path = entry.0;
            let value = &entry.1;
            let (last, parents) = path.split_last().ok_or_else(|| wrong_type(&[]))?;
            let object = walk(root.clone(), parents)?;
            match last_prop(&object, last) {
                Some(prop) => {
                    if prop.value().and_then(|node| node.to_serde_value()).as_ref() != Some(value) {
                        prop.set_value(input(value.clone()));
                    }
                }
                None => {
                    let _unused = object.append(last, input(value.clone()));
                }
            }
        }
        Ok(())
    })
}

/// Walks the object path, creating missing objects.
fn walk(mut object: CstObject, parents: &[&str]) -> Result<CstObject, Error> {
    for (depth, name) in parents.iter().enumerate() {
        object = match last_prop(&object, name) {
            None => object.object_value_or_set(name),
            Some(prop) => prop
                .value()
                .and_then(|node| node.as_object())
                .ok_or_else(|| wrong_type(parents.get(..=depth).unwrap_or(parents)))?,
        };
    }
    Ok(object)
}

/// Walks the object path without creating anything.
fn walk_existing(mut object: CstObject, parents: &[&str]) -> Option<CstObject> {
    for name in parents {
        object = last_prop(&object, name)?.value()?.as_object()?;
    }
    Some(object)
}

/// Builds a wrong-type error for a path.
fn wrong_type(path: &[&str]) -> Error {
    Error::WrongType(if path.is_empty() {
        "(root)".to_owned()
    } else {
        path.join(".")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const USER: &str = "{\n  // mine\n  \"editor.tabSize\": 2, /* keep */\n  \"dx.a\": \"old\",\n  \"nest\": {\n    \"x\": 1,\n  },\n}\n";

    #[test]
    fn a_comment_only_file_gets_the_object() {
        let out = set_keys("// mine\n", &[(&["a"], json!(1i32))]).unwrap();
        assert!(out.starts_with("// mine"), "{out}");
        assert_eq!(parse(&out).unwrap(), json!({"a": 1i32}));
    }

    #[test]
    fn a_missing_key_is_appended_and_user_bytes_stay() {
        let out = set_keys(USER, &[(&["nest", "y"], json!(true))]).unwrap();
        assert!(out.contains("// mine\n  \"editor.tabSize\": 2, /* keep */"));
        assert!(out.contains("\"y\": true"));
    }

    #[test]
    fn a_non_object_on_the_path_is_an_error() {
        let _unused1 = set_keys("{\"a\": 1}", &[(&["a", "b"], json!(1i32))]).unwrap_err();
        let _unused2 = set_keys("{", &[(&["a"], json!(1i32))]).unwrap_err();
    }

    #[test]
    fn a_second_merge_writes_the_same_bytes() {
        let edits: [(&[&str], Value); 2] =
            [(&["dx.a"], json!("new")), (&["nest", "y"], json!(1i32))];
        let once = set_keys(USER, &edits).unwrap();
        assert_eq!(set_keys(&once, &edits).unwrap(), once);
    }

    #[test]
    fn an_unquoted_key_is_renamed() {
        let out = rename_key("{f: {a1: 1}}", &["f"], |name| name == "a1", "a2").unwrap();
        assert_eq!(parse(&out).unwrap(), json!({"f": {"a2": 1i32}}));
    }

    #[test]
    fn append_missing_adds_once() {
        let text = "{\n  // c\n  \"list\": [\"a\"]\n}\n";
        let once = append_missing(text, &["list"], &json!("b")).unwrap();
        assert!(once.contains("// c") && once.contains("\"b\""));
        assert_eq!(append_missing(&once, &["list"], &json!("b")).unwrap(), once);
        assert_eq!(append_missing(&once, &["list"], &json!("a")).unwrap(), once);
    }

    #[test]
    fn append_missing_creates_the_array() {
        let out = append_missing("{}", &["hooks", "list"], &json!({"c": 1i32})).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&out).unwrap(),
            json!({"hooks": {"list": [{"c": 1i32}]}})
        );
    }

    #[test]
    fn bom_and_crlf_survive() {
        let text = "\u{feff}{\r\n  \"a\": 1\r\n}\r\n";
        let out = set_keys(text, &[(&["a"], json!(2i32))]).unwrap();
        assert_eq!(out, "\u{feff}{\r\n  \"a\": 2\r\n}\r\n");
    }

    #[test]
    fn empty_text_creates_the_file() {
        let out = set_keys("", &[(&["a", "b"], json!(1i32))]).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&out).unwrap(),
            json!({"a": {"b": 1i32}})
        );
    }

    #[test]
    fn equal_values_leave_the_text_alone() {
        assert_eq!(set_keys(USER, &[(&["dx.a"], json!("old"))]).unwrap(), USER);
    }

    #[test]
    fn every_duplicate_key_is_removed() {
        let out = remove_keys("{\"a\": 1, \"b\": 0, \"a\": 2}", &[&["a"]]).unwrap();
        assert_eq!(parse(&out).unwrap(), json!({"b": 0i32}));
    }

    #[test]
    fn only_the_dx_key_changes() {
        let out = set_keys(USER, &[(&["dx.a"], json!("new"))]).unwrap();
        assert_eq!(out, USER.replace("\"old\"", "\"new\""));
    }

    #[test]
    fn parse_ignores_comments_and_trailing_commas() {
        assert_eq!(parse(USER).unwrap()["nest"], json!({ "x": 1i32 }));
        assert_eq!(parse("").unwrap(), Value::Null);
    }

    #[test]
    fn remove_array_values_drops_only_the_given_entries() {
        let text = "{\n  // c\n  \"list\": [\"a\", \"b\", \"c\"]\n}\n";
        let out = remove_array_values(text, &["list"], &[json!("b"), json!("z")]).unwrap();
        assert_eq!(parse(&out).unwrap(), json!({"list": ["a", "c"]}));
        assert!(out.contains("// c"), "{out}");
        assert_eq!(
            remove_array_values(&out, &["list"], &[json!("b")]).unwrap(),
            out
        );
        assert_eq!(
            remove_array_values("{}", &["list"], &[json!("b")]).unwrap(),
            "{}"
        );
    }

    #[test]
    fn removing_from_an_empty_file_leaves_it_alone() {
        assert_eq!(remove_keys("", &[&["a"]]).unwrap(), "");
    }

    #[test]
    fn removing_from_an_empty_or_comment_only_file_leaves_it_alone() {
        for text in ["", "\u{feff}", "// mine\n"] {
            assert_eq!(remove_keys(text, &[&["a"]]).unwrap(), text);
            assert_eq!(
                remove_array_values(text, &["l"], &[json!(1i32)]).unwrap(),
                text
            );
            assert_eq!(rename_key(text, &["f"], |_| true, "z").unwrap(), text);
        }
    }

    #[test]
    fn rename_key_keeps_value_and_order() {
        let text = "{\n  \"f\": {\n    \"a:1\": {\"x\": 1}, // c\n    \"b\": {}\n  }\n}\n";
        let out = rename_key(text, &["f"], |name| name.starts_with("a:"), "a:2").unwrap();
        assert_eq!(out, text.replace("a:1", "a:2"));
        let none = rename_key(text, &["g"], |_| true, "z").unwrap();
        assert_eq!(none, text);
    }

    #[test]
    fn the_last_duplicate_key_is_the_one_that_is_set() {
        let out = set_keys("{\"a\": 1, \"a\": 2}", &[(&["a"], json!(3i32))]).unwrap();
        assert_eq!(parse(&out).unwrap(), json!({"a": 3i32}));
    }

    #[test]
    fn the_wrong_type_error_names_the_full_path() {
        let text = "{\"a\": {\"b\": 1}}";
        let set_error = set_keys(text, &[(&["a", "b", "c"], json!(1i32))]).unwrap_err();
        assert_eq!(set_error, Error::WrongType("a.b".to_owned()));
        let append_error = append_missing(text, &["a", "b", "c"], &json!(1i32)).unwrap_err();
        assert_eq!(append_error, Error::WrongType("a.b".to_owned()));
        let root_error = set_keys("{}", &[(&[], json!(1i32))]).unwrap_err();
        assert_eq!(root_error, Error::WrongType("(root)".to_owned()));
    }
}
