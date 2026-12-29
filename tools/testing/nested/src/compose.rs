use alloc::collections::BTreeMap;
use serde_json::{Value, json};

const LICENSE_EXTENSION: &str =
    "dx_licenses = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")";

const LICENSE_ACCEPT: &str = "dx_licenses.accept(";

pub const RULES_DX_PATCHES_INCLUDE: &str =
    "include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Composed {
    pub files: BTreeMap<String, String>,
    pub module_body: String,
    pub preset: String,
}

impl Composed {
    #[inline]
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let field = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("composed consumer: no `{key}` string"))
        };
        let files = value
            .get("files")
            .and_then(Value::as_object)
            .ok_or("composed consumer: no `files` object")?
            .iter()
            .map(|(rel, text)| {
                text.as_str()
                    .map(|body| (rel.clone(), body.to_owned()))
                    .ok_or_else(|| format!("composed consumer: {rel} is not a string"))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            files,
            module_body: field("module_body")?,
            preset: field("preset")?,
        })
    }

    #[must_use]
    #[inline]
    pub fn to_value(&self) -> Value {
        json!({
            "files": self.files,
            "module_body": self.module_body,
            "preset": self.preset,
        })
    }
}

#[must_use]
#[inline]
pub fn local_override_repos(module: &str) -> Vec<String> {
    module
        .split("local_path_override(")
        .skip(1)
        .filter_map(|call| {
            let args = call.split_once(')').map_or(call, |(head, _)| head);
            let (_, rest) = args.split_once("module_name")?;
            let quoted = rest
                .trim_start()
                .strip_prefix('=')?
                .trim_start()
                .strip_prefix('"')?;
            let (name, _) = quoted.split_once('"')?;
            Some(format!("repository @@{name}+"))
        })
        .collect()
}

#[inline]
pub fn consumer_fixture(snapshot: &str, lang: &str) -> Result<BTreeMap<String, String>, String> {
    let prefix = format!("{lang}/tests/consumer/");
    let files: BTreeMap<String, String> =
        serde_json::from_str(snapshot).map_err(|error| format!("consumer snapshot: {error}"))?;
    Ok(files
        .into_iter()
        .filter_map(|(path, text)| Some((path.strip_prefix(&prefix)?.to_owned(), text)))
        .collect())
}

#[inline]
pub fn consumer_fixtures(
    snapshot: &str,
    langs: &[&str],
) -> Result<BTreeMap<String, String>, String> {
    let mut files = BTreeMap::new();
    for (index, lang) in langs.iter().enumerate() {
        let fixture = consumer_fixture(snapshot, lang)?;
        if fixture.is_empty() {
            return Err(format!("{lang}/tests/consumer/ has no files"));
        }
        if index == 0 {
            files.extend(fixture);
            continue;
        }
        for (rel, text) in fixture {
            if rel == "consumer.MODULE.bazel" {
                let (accepts, rest): (Vec<String>, Vec<String>) = statements(&module_body(&text))
                    .into_iter()
                    .filter(|statement| {
                        statement != LICENSE_EXTENSION && statement != RULES_DX_PATCHES_INCLUDE
                    })
                    .partition(|statement| statement.starts_with(LICENSE_ACCEPT));
                if !rest.is_empty() {
                    return Err(format!(
                        "{lang}/tests/consumer/consumer.MODULE.bazel has module lines; only the first language may"
                    ));
                }
                if !accepts.is_empty() {
                    let module = files.entry("consumer.MODULE.bazel".to_owned()).or_default();
                    if !module.lines().any(|line| line == LICENSE_EXTENSION) {
                        module.push_str(LICENSE_EXTENSION);
                        module.push('\n');
                    }
                    for accept in accepts {
                        module.push_str(&accept);
                        module.push('\n');
                    }
                }
                continue;
            }
            let moved = if rel == "BUILD.bazel" || rel.ends_with("/BUILD.bazel") {
                rebased_labels(&text, lang)
            } else {
                text
            };
            files.extend([(format!("{lang}/{rel}"), moved)]);
        }
    }
    Ok(files)
}

fn rebased_labels(text: &str, package: &str) -> String {
    let mut parts = text.split("\"//");
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |mut out, label| {
        out.push_str("\"//");
        if !label.starts_with("conditions:") && !label.starts_with("visibility:") {
            out.push_str(package);
            if !label.starts_with(':') {
                out.push('/');
            }
        }
        out.push_str(label);
        out
    })
}

fn statements(body: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in body.lines().filter(|line| !line.trim().is_empty()) {
        match found.last_mut() {
            Some(statement) if line.starts_with([' ', ')', ']', '}']) => {
                statement.push('\n');
                statement.push_str(line);
            }
            _ => found.push(line.to_owned()),
        }
    }
    found
}

#[must_use]
#[inline]
pub fn module_body(module: &str) -> String {
    module
        .lines()
        .filter(|line| {
            let trimmed = line.trim_start();
            !trimmed.starts_with('#')
                && !trimmed.starts_with("module(")
                && !trimmed.starts_with("bazel_dep(")
        })
        .fold(String::new(), |mut out, line| {
            out.extend([format!("{line}\n")]);
            out
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_module_bazel::local_rules_dx;
    use std::path::Path;

    const SNIPPET: &str = "bazel_dep(name = \"rules_dx\", version = \"0.0.0\")\nbazel_dep(name = \"rules_cc\", version = \"0.2.22\")\nregister_toolchains(\"@llvm//toolchain:all\")\n";

    #[test]
    fn local_override_repos_names_one_override() {
        let module = format!(
            "bazel_dep(name = \"rules_dx\")\n{}",
            local_rules_dx(Path::new("/src"))
        );
        assert_eq!(local_override_repos(&module), ["repository @@rules_dx+"]);
    }

    #[test]
    fn local_override_repos_names_each_override() {
        let module = "local_path_override(module_name = \"a\", path = \"/a\")\nlocal_path_override(\n    path = \"/b\",\n    module_name=\"b\",\n)\n";
        assert_eq!(
            local_override_repos(module),
            ["repository @@a+", "repository @@b+"]
        );
    }

    #[test]
    fn local_override_repos_is_empty_without_overrides() {
        assert_eq!(local_override_repos(SNIPPET), Vec::<String>::new());
    }

    #[test]
    fn local_override_repos_ignores_archive_overrides() {
        let module = "archive_override(\n    module_name = \"rules_flutter\",\n    urls = [\"https://x\"],\n)\n";
        assert_eq!(local_override_repos(module), Vec::<String>::new());
    }

    #[test]
    fn composed_round_trips_through_json() {
        let composed = Composed {
            files: BTreeMap::from([("go/BUILD.bazel".to_owned(), "g".to_owned())]),
            module_body: "include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n".to_owned(),
            preset: "common --x\n".to_owned(),
        };
        assert_eq!(Composed::from_value(&composed.to_value()), Ok(composed));
        let error = Composed::from_value(&json!({"files": {"a": 1}})).expect_err("not a string");
        assert!(error.contains("a is not a string"), "{error}");
    }

    #[test]
    fn consumer_fixture_keeps_one_language_under_its_relative_path() {
        let snapshot =
            r#"{"go/tests/consumer/BUILD.bazel": "a", "rust/tests/consumer/BUILD.bazel": "b"}"#;
        let files = consumer_fixture(snapshot, "go").expect("parses");
        assert_eq!(
            files,
            BTreeMap::from([("BUILD.bazel".to_owned(), "a".to_owned())])
        );
        let _failure = consumer_fixture("[]", "go").unwrap_err();
    }

    #[test]
    fn consumer_fixtures_put_later_languages_under_their_name() {
        let snapshot = r##"{
            "java/tests/consumer/BUILD.bazel": "j",
            "java/tests/consumer/consumer.MODULE.bazel": "module(name = \"m\")\n",
            "kotlin/tests/consumer/BUILD.bazel": "k",
            "kotlin/tests/consumer/consumer.MODULE.bazel": "# yours\nmodule(name = \"m\")\n\nbazel_dep(name = \"rules_dx\", version = \"0\")\ninclude(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n"
        }"##;
        let files = consumer_fixtures(snapshot, &["java", "kotlin"]).expect("composes");
        assert_eq!(
            files.keys().map(String::as_str).collect::<Vec<_>>(),
            ["BUILD.bazel", "consumer.MODULE.bazel", "kotlin/BUILD.bazel"]
        );
        assert_eq!(files["kotlin/BUILD.bazel"], "k");
    }

    #[test]
    fn consumer_fixtures_move_the_root_labels_of_a_later_language() {
        let build = "deps = [\"//:a\", \"//src:b\", \":c\", \"//visibility:public\", \"@r//x:y\"]\n";
        let moved = "deps = [\"//java:a\", \"//java/src:b\", \":c\", \"//visibility:public\", \"@r//x:y\"]\n";
        let snapshot = json!({
            "go/tests/consumer/BUILD.bazel": build,
            "java/tests/consumer/src/test/java/BUILD.bazel": build,
            "java/tests/consumer/Note.java": build,
        });
        let files =
            consumer_fixtures(&snapshot.to_string(), &["go", "java"]).expect("composes");
        assert_eq!(files["BUILD.bazel"], build);
        assert_eq!(files["java/src/test/java/BUILD.bazel"], moved);
        assert_eq!(files["java/Note.java"], build);
    }

    #[test]
    fn consumer_fixtures_refuse_module_lines_of_a_later_language() {
        let snapshot = r#"{
            "java/tests/consumer/BUILD.bazel": "j",
            "go/tests/consumer/BUILD.bazel": "g",
            "go/tests/consumer/consumer.MODULE.bazel": "go = use_extension(\"x\", \"go\")\n"
        }"#;
        let error = consumer_fixtures(snapshot, &["java", "go"]).expect_err("module lines");
        assert!(
            error.contains("go/tests/consumer/consumer.MODULE.bazel"),
            "{error}"
        );
        let _files = consumer_fixtures(snapshot, &["go", "java"]).unwrap();
    }

    #[test]
    fn consumer_fixtures_carry_the_license_accepts_of_a_later_language() {
        let snapshot = r#"{
            "go/tests/consumer/BUILD.bazel": "g",
            "go/tests/consumer/consumer.MODULE.bazel": "module(name = \"m\")\n",
            "cc/tests/consumer/BUILD.bazel": "c",
            "cc/tests/consumer/consumer.MODULE.bazel": "module(name = \"m\")\ndx_licenses = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")\ndx_licenses.accept(ids = [\"vs\"])\n"
        }"#;
        let files = consumer_fixtures(snapshot, &["go", "cc"]).expect("composes");
        assert_eq!(
            module_body(&files["consumer.MODULE.bazel"]),
            format!("{LICENSE_EXTENSION}\ndx_licenses.accept(ids = [\"vs\"])\n")
        );
    }

    #[test]
    fn consumer_fixtures_carry_a_license_accept_of_several_lines() {
        let accept = "dx_licenses.accept(\n    ids = [\n        \"a\",\n        \"b\",\n    ],\n    terms_sha256 = {\n        \"a\": \"1\",\n        \"b\": \"2\",\n    },\n)\n";
        let module = format!(
            "module(name = \"m\")\n\n{RULES_DX_PATCHES_INCLUDE}\n\n{LICENSE_EXTENSION}\n{accept}"
        );
        let snapshot = json!({
            "go/tests/consumer/consumer.MODULE.bazel": "module(name = \"m\")\n",
            "cc/tests/consumer/consumer.MODULE.bazel": module,
        });
        let files = consumer_fixtures(&snapshot.to_string(), &["go", "cc"]).expect("composes");
        assert_eq!(
            module_body(&files["consumer.MODULE.bazel"]),
            format!("{LICENSE_EXTENSION}\n{accept}")
        );
    }

    #[test]
    fn consumer_fixtures_refuse_a_missing_language() {
        let snapshot = r#"{"java/tests/consumer/BUILD.bazel": "j"}"#;
        let error = consumer_fixtures(snapshot, &["java", "scala"]).expect_err("no scala");
        assert!(error.contains("scala/tests/consumer/"), "{error}");
    }

    #[test]
    fn module_body_drops_the_lines_the_consumer_writes() {
        let module = "# yours\nmodule(name = \"m\")\nbazel_dep(name = \"rules_dx\", version = \"0\")\ninclude(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\ngo = use_extension(\"x\", \"go\")\n";
        assert_eq!(
            module_body(module),
            "include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\ngo = use_extension(\"x\", \"go\")\n"
        );
    }
}
