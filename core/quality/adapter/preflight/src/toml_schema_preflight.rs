use quality_manifest::problem::Problem;
use serde_json::Value;
use toml_parser::Source;
use toml_parser::lexer::TokenKind;

pub const RULE_MISSING: &str = "schema-missing";
pub const RULE_REF: &str = "schema-ref";
pub const RULE_REMOTE: &str = "schema-remote";
pub const RULE_UNREAD: &str = "schema-unread";

const UNCHECKED_REFS: &[&str] = &["$dynamicRef", "$recursiveRef"];

fn unread(line: &str) -> Problem {
    Problem::on_file(
        RULE_UNREAD,
        format!(
            "not validated: `{line}` is not read; name one schema, in a line `#:schema ./path/to/schema.json` above the first key or table"
        ),
    )
}

fn schema_directive(comment: &str) -> Option<&str> {
    let mut words = comment.strip_prefix("#:")?.split_whitespace();
    (words.next() == Some("schema")).then(|| words.next().unwrap_or_default())
}

fn declared_schema(text: &str) -> Result<Option<String>, Problem> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut in_header = true;
    let mut declared = None;
    for token in Source::new(text).lex() {
        match token.kind() {
            TokenKind::Whitespace | TokenKind::Newline => {}
            TokenKind::Comment => {
                let span = token.span();
                let comment = text.get(span.start()..span.end()).unwrap_or_default();
                match schema_directive(comment) {
                    None => {}
                    Some(path) if in_header && declared.is_none() && !path.is_empty() => {
                        declared = Some(path.to_owned());
                    }
                    Some(_) => return Err(unread(comment.trim_end())),
                }
            }
            _ => in_header = false,
        }
    }
    if declared.is_some() {
        return Ok(declared);
    }
    let Ok(doc) = toml_edit::Document::parse(text) else {
        return Ok(None);
    };
    match doc.get("$schema").and_then(toml_edit::Item::as_str) {
        Some(path) if !path.starts_with(['.', '/']) && !path.contains("://") => {
            Err(unread(&format!("\"$schema\" = \"{path}\"")))
        }
        found => Ok(found.map(str::to_owned)),
    }
}

#[inline]
pub fn check_config(text: &str) -> Result<(), String> {
    let doc = toml_edit::Document::parse(text)
        .map_err(|err| format!("the taplo config is not valid TOML: {err}"))?;
    let in_rule = doc
        .get("rule")
        .and_then(|rules| rules.clone().into_array_of_tables().ok())
        .is_some_and(|rules| rules.iter().any(|rule| rule.contains_key("schema")));
    if in_rule || doc.contains_key("schema") {
        return Err(
            "the taplo config may not set `schema`: name the schema in each TOML file with a line `#:schema ./path/to/schema.json` at the top"
                .to_owned(),
        );
    }
    Ok(())
}

fn beside(file: &str, declared: &str) -> Option<String> {
    if declared.contains("://") || declared.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = file.split('/').collect();
    let _file_name = parts.pop();
    for part in declared.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                let _parent = parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    Some(parts.join("/"))
}

fn unchecked_ref(schema: &Value) -> Option<(&str, &str)> {
    match *schema {
        Value::Object(ref fields) => fields
            .iter()
            .find_map(|(key, value)| {
                let target = value.as_str()?;
                let unchecked = UNCHECKED_REFS.contains(&key.as_str())
                    || (key == "$ref" && !target.is_empty() && !target.starts_with('#'));
                unchecked.then_some((key.as_str(), target))
            })
            .or_else(|| fields.values().find_map(unchecked_ref)),
        Value::Array(ref items) => items.iter().find_map(unchecked_ref),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => None,
    }
}

#[inline]
pub fn check_schema<'text>(
    file: &str,
    text: &[u8],
    staged: impl Fn(&str) -> Option<&'text [u8]>,
) -> Option<Problem> {
    let declared = match declared_schema(core::str::from_utf8(text).ok()?) {
        Ok(found) => found?,
        Err(problem) => return Some(problem),
    };
    let Some(path) = beside(file, &declared) else {
        return Some(Problem::on_file(
            RULE_REMOTE,
            format!(
                "not validated: the schema {declared} is not a file of this repository; check in a copy and name it by its relative path"
            ),
        ));
    };
    let Some(schema) = staged(&path) else {
        return Some(Problem::on_file(
            RULE_MISSING,
            format!(
                "not validated: the schema {path} is not an input; check that the file exists and add it to the schemas of the target that owns {file}"
            ),
        ));
    };
    let schema = serde_json::from_slice(schema).ok()?;
    unchecked_ref(&schema).map(|(key, target)| {
        Problem::on_file(
            RULE_REF,
            format!(
                "not validated: the schema {path} has the {key} {target}, which is not followed; put the definition in {path} and point to it with a $ref that starts with #/"
            ),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schema_is_checked_only_when_it_is_a_staged_file_that_stands_alone() {
        const STAGED: &[(&str, &str)] = &[
            ("a/own.json", r##"{"$ref": "#/definitions/x"}"##),
            (
                "a/named.json",
                r#"{"properties": {"$ref": {"type": "string"}}}"#,
            ),
            ("shared/plain.json", "{}"),
            (
                "shared/split.json",
                r#"{"items": [{"$ref": "../a/own.json#/x"}]}"#,
            ),
            (
                "shared/dynamic.json",
                r#"{"items": {"$dynamicRef": "../a/own.json#x"}}"#,
            ),
            (
                "shared/node.json",
                r##"{"items": {"$dynamicRef": "#node"}}"##,
            ),
            ("shared/broken.json", "{"),
        ];
        for (name, text, want) in [
            ("no schema", "a = 1\n", None),
            ("ref within the file", "#:schema ./own.json\n", None),
            ("property named $ref", "#:schema named.json\n", None),
            (
                "parent directory",
                "# why\n\n#:schema ../shared/plain.json\n",
                None,
            ),
            ("schema key", "\"$schema\" = \"./own.json\"\n", None),
            (
                "directive below the header",
                "a = 1\n#:schema ./own.json\n",
                Some((RULE_UNREAD, "#:schema ./own.json")),
            ),
            (
                "directive after a value",
                "a = 1 #:schema ./own.json\n",
                Some((RULE_UNREAD, "#:schema ./own.json")),
            ),
            (
                "second directive",
                "#:schema ./own.json\n#:schema ./named.json\n",
                Some((RULE_UNREAD, "#:schema ./named.json")),
            ),
            (
                "directive without a path",
                "#:schema\na = 1\n",
                Some((RULE_UNREAD, "#:schema")),
            ),
            (
                "directive in a string",
                "a = \"\"\"\n#:schema ./own.json\n\"\"\"\n",
                None,
            ),
            (
                "schema key without ./",
                "\"$schema\" = \"own.json\"\n",
                Some((RULE_UNREAD, "own.json")),
            ),
            (
                "schema that is not JSON",
                "#:schema ../shared/broken.json\n",
                None,
            ),
            (
                "remote directive",
                "#:schema https://e.test/t.json\n",
                Some((RULE_REMOTE, "https://e.test/t.json")),
            ),
            (
                "remote schema key",
                "\"$schema\" = \"http://e.test/t.json\"\n",
                Some((RULE_REMOTE, "http://e.test/t.json")),
            ),
            (
                "absolute path",
                "#:schema /etc/t.json\n",
                Some((RULE_REMOTE, "/etc/t.json")),
            ),
            (
                "outside the repository",
                "#:schema ../../t.json\n",
                Some((RULE_REMOTE, "../../t.json")),
            ),
            (
                "not staged",
                "#:schema ../shared/gone.json\n",
                Some((RULE_MISSING, "shared/gone.json")),
            ),
            (
                "ref to another file",
                "#:schema ../shared/split.json\n",
                Some((RULE_REF, "$ref ../a/own.json#/x")),
            ),
            (
                "dynamic ref to another file",
                "#:schema ../shared/dynamic.json\n",
                Some((RULE_REF, "$dynamicRef ../a/own.json#x")),
            ),
            (
                "dynamic ref within the file",
                "#:schema ../shared/node.json\n",
                Some((RULE_REF, "$dynamicRef #node")),
            ),
        ] {
            let found = check_schema("a/f.toml", text.as_bytes(), |path| {
                STAGED
                    .iter()
                    .find(|staged| staged.0 == path)
                    .map(|staged| staged.1.as_bytes())
            });
            assert_eq!(
                found.as_ref().map(|problem| problem.rule),
                want.map(|(rule, _)| rule),
                "{name}: {found:?}"
            );
            if let Some((problem, (_, named))) = found.zip(want) {
                assert!(problem.message.contains(named), "{name}: {problem:?}");
            }
        }
    }
    #[test]
    fn a_config_may_not_choose_or_turn_off_schemas() {
        for (text, refused) in [
            (
                "exclude = [\"a.toml\"]\n[formatting]\nreorder_keys = true\n",
                false,
            ),
            ("[[rule]]\nformatting = {}\n", false),
            ("[schema]\nenabled = false\n", true),
            ("[schema]\nurl = \"http://e.test/s.json\"\n", true),
            ("schema.path = \"s.json\"\n", true),
            (
                "[[rule]]\ninclude = [\"a.toml\"]\n[rule.schema]\nenabled = false\n",
                true,
            ),
            ("rule = [{ schema = { enabled = false } }]\n", true),
            ("[schema\n", true),
        ] {
            assert_eq!(check_config(text).is_err(), refused, "{text}");
        }
    }
}
