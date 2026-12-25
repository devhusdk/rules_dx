use quality_manifest::problem::Problem;
use serde_json::Value;

pub const RULE_EXTERNAL_REF: &str = "schema-external-ref";
pub const RULE_MISSING: &str = "schema-missing";
pub const RULE_REMOTE: &str = "schema-remote";

fn declared_schema(text: &str) -> Option<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let header = text
        .lines()
        .map(str::trim)
        .take_while(|line| line.is_empty() || line.starts_with('#'))
        .filter_map(|line| line.strip_prefix("#:"))
        .find_map(|directive| {
            let mut words = directive.split_whitespace();
            (words.next() == Some("schema"))
                .then(|| words.next())
                .flatten()
        });
    if let Some(declared) = header {
        return Some(declared.to_owned());
    }
    let doc = toml_edit::Document::parse(text).ok()?;
    Some(doc.get("$schema")?.as_str()?.to_owned())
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

fn external_ref(schema: &Value) -> Option<&str> {
    match *schema {
        Value::Object(ref fields) => fields
            .get("$ref")
            .and_then(Value::as_str)
            .filter(|reference| !reference.is_empty() && !reference.starts_with('#'))
            .or_else(|| fields.values().find_map(external_ref)),
        Value::Array(ref items) => items.iter().find_map(external_ref),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => None,
    }
}

#[inline]
pub fn check_schema<'text>(
    file: &str,
    text: &[u8],
    staged: impl Fn(&str) -> Option<&'text [u8]>,
) -> Option<Problem> {
    let declared = declared_schema(core::str::from_utf8(text).ok()?)?;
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
    external_ref(&schema).map(|reference| {
        Problem::on_file(
            RULE_EXTERNAL_REF,
            format!(
                "not validated: the schema {path} has the $ref {reference} to another file; put the definition in {path} and point the $ref to it with #/"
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
                "a = 1\n#:schema https://e.test/t.json\n",
                None,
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
                Some((RULE_EXTERNAL_REF, "../a/own.json#/x")),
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
}
