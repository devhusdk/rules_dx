use dx_error::DxError;
use dx_plan::plan;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const QUERY_EXPRESSION: &str = "kind(\"proto_library rule\", //...)";

const QUERY_OPTIONS: [&str; 4] = [
    "--keep_going",
    "--output=streamed_jsonproto",
    "--proto:output_rule_attrs=import_prefix,srcs,strip_import_prefix",
    "--noproto:default_values",
];

const PARTIAL_QUERY: i32 = 3;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Mapping {
    prefix: String,
    root: String,
}

impl Mapping {
    fn changes_paths(&self) -> bool {
        !self.root.is_empty() || !self.prefix.is_empty()
    }

    fn import_path(&self, path: &str) -> Option<String> {
        let rest = if self.root.is_empty() {
            path
        } else {
            path.strip_prefix(&self.root)?.strip_prefix('/')?
        };
        Some(join(&self.prefix, rest))
    }
}

#[derive(Debug, Default)]
pub(crate) struct ImportRoots {
    mappings: Vec<Mapping>,
    sources: BTreeMap<String, Mapping>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Staged {
    pub checked: bool,
    pub import_path: String,
    pub path: String,
}

pub(crate) fn query_argv(startup: &[String]) -> Result<Vec<String>, DxError> {
    plan::bazel_argv(
        "query",
        &QUERY_OPTIONS.map(str::to_owned),
        &[],
        &[],
        &[QUERY_EXPRESSION.to_owned()],
        startup,
    )
}

pub(crate) fn parse(
    code: Option<i32>,
    stdout: &[u8],
    stderr: &[u8],
) -> Result<ImportRoots, DxError> {
    if !matches!(code, Some(0i32 | PARTIAL_QUERY)) {
        return Err(DxError::infra(format!(
            "could not list the proto_library targets: {}",
            String::from_utf8_lossy(stderr).trim()
        )));
    }
    let mut roots = ImportRoots::default();
    for line in String::from_utf8_lossy(stdout)
        .lines()
        .filter(|line| !line.trim().is_empty())
    {
        let target: Value = serde_json::from_str(line).map_err(|error| {
            DxError::infra(format!("could not read the proto_library targets: {error}"))
        })?;
        roots.add(&target);
    }
    Ok(roots)
}

impl ImportRoots {
    fn add(&mut self, target: &Value) {
        let rule = target.get("rule");
        let name = rule
            .and_then(|rule| rule.get("name"))
            .and_then(Value::as_str);
        let Some((package, _)) = name.and_then(local_label) else {
            return;
        };
        let attributes = rule
            .and_then(|rule| rule.get("attribute"))
            .and_then(Value::as_array);
        let attribute = |wanted: &str| {
            attributes?
                .iter()
                .find(|entry| entry.get("name").and_then(Value::as_str) == Some(wanted))
        };
        let text = |wanted: &str| {
            attribute(wanted)
                .and_then(|entry| entry.get("stringValue"))
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
        };
        let root = match text("strip_import_prefix") {
            Some(strip) => match strip.strip_prefix('/') {
                Some(from_repo) => from_repo.trim_end_matches('/').to_owned(),
                None => join(package, strip.trim_end_matches('/').trim_start_matches('.')),
            },
            None => String::new(),
        };
        let mapping = Mapping {
            prefix: text("import_prefix")
                .unwrap_or_default()
                .trim_matches('/')
                .to_owned(),
            root,
        };
        let sources = attribute("srcs")
            .and_then(|entry| entry.get("stringListValue"))
            .and_then(Value::as_array);
        for source in sources.into_iter().flatten().filter_map(Value::as_str) {
            if let Some((folder, file)) = local_label(source) {
                drop(self.sources.insert(join(folder, file), mapping.clone()));
            }
        }
        if mapping.changes_paths() && !self.mappings.contains(&mapping) {
            self.mappings.push(mapping);
        }
    }

    pub(crate) fn changes_paths(&self) -> bool {
        !self.mappings.is_empty()
    }

    pub(crate) fn stage(&self, committed: &BTreeSet<String>) -> Result<Vec<Staged>, DxError> {
        let mut staged: BTreeMap<String, (String, bool)> = BTreeMap::new();
        for path in committed {
            let source = self.sources.get(path);
            let import_path = match source {
                Some(mapping) => mapping.import_path(path),
                None => self
                    .mappings
                    .iter()
                    .filter_map(|mapping| Some((mapping.root.len(), mapping.import_path(path)?)))
                    .max_by_key(|(depth, _)| *depth)
                    .map(|(_, import_path)| import_path),
            }
            .unwrap_or_else(|| path.clone());
            let checked = source.is_some();
            match staged.get(&import_path) {
                Some((other, true)) if checked => {
                    return Err(DxError::failure(format!(
                        "{other} and {path} are both imported as {import_path}"
                    )));
                }
                Some((_, true)) => {}
                Some(_) | None => drop(staged.insert(import_path, (path.clone(), checked))),
            }
        }
        Ok(staged
            .into_iter()
            .map(|(import_path, (path, checked))| Staged {
                checked,
                import_path,
                path,
            })
            .collect())
    }
}

fn local_label(label: &str) -> Option<(&str, &str)> {
    label
        .trim_start_matches('@')
        .strip_prefix("//")?
        .split_once(':')
}

fn join(folder: &str, rest: &str) -> String {
    let rest = rest.trim_start_matches('/');
    match (folder.is_empty(), rest.is_empty()) {
        (true, _) => rest.to_owned(),
        (false, true) => folder.to_owned(),
        (false, false) => format!("{folder}/{rest}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(name: &str, srcs: &[&str], strip: Option<&str>, prefix: Option<&str>) -> String {
        let mut attributes = vec![serde_json::json!({"name": "srcs", "stringListValue": srcs})];
        for (attribute, value) in [("strip_import_prefix", strip), ("import_prefix", prefix)] {
            if let Some(value) = value {
                attributes.push(serde_json::json!({"name": attribute, "stringValue": value}));
            }
        }
        serde_json::json!({"type": "RULE", "rule": {"name": name, "attribute": attributes}})
            .to_string()
    }

    fn roots(libraries: &[String]) -> ImportRoots {
        parse(Some(0), libraries.join("\n").as_bytes(), b"").expect("roots")
    }

    fn staged(roots: &ImportRoots, committed: &[&str]) -> Vec<(String, String, bool)> {
        let committed = committed.iter().map(|path| (*path).to_owned()).collect();
        roots
            .stage(&committed)
            .expect("staged")
            .into_iter()
            .map(|file| (file.path, file.import_path, file.checked))
            .collect()
    }

    fn row(path: &str, import_path: &str, checked: bool) -> (String, String, bool) {
        (path.to_owned(), import_path.to_owned(), checked)
    }

    #[test]
    fn plain_libraries_leave_paths_alone() {
        let roots = roots(&[library("//a:a_proto", &["//a:a.proto"], None, None)]);
        assert!(!roots.changes_paths());
    }

    #[test]
    fn files_take_the_path_their_library_is_imported_by() {
        let roots = roots(&[
            library(
                "//proto/user/v1:user_proto",
                &["//proto/user/v1:user.proto"],
                Some("/proto"),
                None,
            ),
            library(
                "//api:api_proto",
                &["//api:v1/api.proto"],
                Some("v1"),
                Some("acme"),
            ),
        ]);
        assert!(roots.changes_paths());
        assert_eq!(
            staged(
                &roots,
                &[
                    "api/v1/api.proto",
                    "other/x.proto",
                    "proto/gone/v1/gone.proto",
                    "proto/user/v1/user.proto",
                ]
            ),
            [
                row("api/v1/api.proto", "acme/api.proto", true),
                row("proto/gone/v1/gone.proto", "gone/v1/gone.proto", false),
                row("other/x.proto", "other/x.proto", false),
                row("proto/user/v1/user.proto", "user/v1/user.proto", true),
            ]
        );
    }

    #[test]
    fn a_library_source_wins_over_another_file_with_its_import_path() {
        let roots = roots(&[library(
            "//proto:a_proto",
            &["//proto:a.proto"],
            Some("/proto"),
            None,
        )]);
        assert_eq!(
            staged(&roots, &["a.proto", "proto/a.proto"]),
            [row("proto/a.proto", "a.proto", true)]
        );
    }

    #[test]
    fn two_sources_with_one_import_path_are_named() {
        let roots = roots(&[
            library("//x:a_proto", &["//x:a.proto"], Some("/x"), None),
            library("//y:a_proto", &["//y:a.proto"], Some("/y"), None),
        ]);
        let committed = ["x/a.proto", "y/a.proto"].map(str::to_owned).into();
        let error = roots.stage(&committed).expect_err("clash");
        assert!(
            error.message().contains("x/a.proto and y/a.proto"),
            "{error}"
        );
    }

    #[test]
    fn a_query_that_fails_is_not_read_as_no_libraries() {
        let error = parse(Some(1), b"", b"broken").expect_err("failed");
        assert!(error.message().contains("broken"), "{error}");
    }
}
