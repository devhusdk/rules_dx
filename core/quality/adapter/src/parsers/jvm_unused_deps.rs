//! Parser for jvm unused deps output.

use std::collections::BTreeSet;

use serde::Deserialize;

use super::common::ParseError;
use super::rust_unused_deps::UnusedDependency;

/// Rule id for a dependency the build declares but no code uses.
pub const RULE_ID: &str = "unused_deps";

const UPSTREAM_SUFFIX: &str = "_upstream";

const SCALAC_UNUSED_DEP_CODE: &str = "scalac.unused.dep";

const SCALAC_MISSING_DEP_CODE: &str = "scalac.missing.dep";

#[derive(Debug, Deserialize)]
struct Header {
    label: String,
    package: String,
    target: String,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Entry {
    Classpath { jar: String, label: String },
    Dep { dep: String, jars: Vec<String> },
    Known { known: String },
}

#[derive(Debug)]
struct DepsMap {
    deps: Vec<Dep>,
    indirect: Vec<Indirect>,
    package: String,
    target: String,
}

#[derive(Debug)]
struct Indirect {
    jar: String,
    label: String,
}

#[derive(Debug)]
struct Dep {
    jars: Vec<String>,
    label: String,
}

/// A dependency the code uses but the target does not declare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingDependency {
    /// Label of the missing dependency.
    pub label: String,
    /// Package of the target that needs it.
    pub package: String,
    /// Name of the target that needs it.
    pub target: String,
}

impl MissingDependency {
    /// Returns the message that tells the user what to add.
    #[must_use]
    pub fn message(&self) -> String {
        format!(
            "`{}` is used by `{}` but is not in its deps",
            self.label, self.target
        )
    }
}

#[derive(Debug, Deserialize)]
struct ScalacLog {
    diagnostics: Vec<ScalacDiagnostic>,
}

#[derive(Debug, Deserialize)]
struct ScalacDiagnostic {
    code: String,
    message: String,
}

/// Path mapping rewrites the configuration segment of `bazel-out` paths to `cfg` in compiler outputs.
fn config_free(path: &str) -> String {
    match path
        .strip_prefix("bazel-out/")
        .and_then(|rest| rest.split_once('/'))
    {
        Some((_, tail)) => format!("bazel-out/cfg/{tail}"),
        None => path.to_owned(),
    }
}

fn read_map(tool: &'static str, bytes: &[u8]) -> Result<DepsMap, ParseError> {
    let json = |err: serde_json::Error| ParseError::Json {
        detail: err.to_string(),
        tool,
    };
    let mut lines = bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace));
    let Some(first) = lines.next() else {
        return Err(ParseError::Shape {
            detail: "empty dependency map".to_owned(),
            tool,
        });
    };
    let header: Header = serde_json::from_slice(first).map_err(json)?;
    let mut known = BTreeSet::new();
    let mut deps = Vec::new();
    let mut classpath = Vec::new();
    for line in lines {
        match serde_json::from_slice(line).map_err(json)? {
            Entry::Dep { dep, jars: raw_jars } => {
                let jars: Vec<String> = raw_jars.iter().map(|jar| config_free(jar)).collect();
                known.extend(jars.iter().cloned());
                deps.push(Dep { jars, label: dep });
            }
            Entry::Known { known: jar } => {
                let _: bool = known.insert(config_free(&jar));
            }
            Entry::Classpath { jar, label } => classpath.push(Indirect {
                jar: config_free(&jar),
                label,
            }),
        }
    }
    let indirect = classpath
        .into_iter()
        .filter(|item| !known.contains(&item.jar) && item.label != header.label)
        .map(|item| Indirect {
            jar: item.jar,
            label: item
                .label
                .strip_suffix(UPSTREAM_SUFFIX)
                .unwrap_or(&item.label)
                .to_owned(),
        })
        .collect();
    Ok(DepsMap {
        deps,
        indirect,
        package: header.package,
        target: header.target,
    })
}

/// Parses the jdeps report into the dependencies in the deps map that no jar is used from.
pub fn parse_unused_dependencies(
    tool: &'static str,
    map: &[u8],
    jdeps: &[u8],
) -> Result<Vec<UnusedDependency>, ParseError> {
    let deps_map = read_map(tool, map)?;
    let used = used_jars(jdeps).map_err(|detail| ParseError::Shape { detail, tool })?;
    Ok(deps_map
        .deps
        .iter()
        .filter(|dep| !dep.jars.is_empty() && !dep.jars.iter().any(|jar| used.contains(jar)))
        .map(|dep| {
            let name = dep.label.rsplit(':').next().unwrap_or(&dep.label);
            UnusedDependency {
                crate_name: dep.label.clone(),
                dependency: name.to_owned(),
                package: deps_map.package.clone(),
                target: deps_map.target.clone(),
            }
        })
        .collect())
}

/// Parses the build output into the dependencies the code uses but the target does not declare.
pub fn parse_missing_dependencies(
    tool: &'static str,
    map: &[u8],
    jdeps: &[u8],
) -> Result<Vec<MissingDependency>, ParseError> {
    let deps_map = read_map(tool, map)?;
    let used = used_jars(jdeps).map_err(|detail| ParseError::Shape { detail, tool })?;
    let mut labels = BTreeSet::new();
    for item in deps_map
        .indirect
        .iter()
        .filter(|item| used.contains(&item.jar))
    {
        let _: bool = labels.insert(item.label.clone());
    }
    Ok(labels
        .into_iter()
        .map(|label| MissingDependency {
            label,
            package: deps_map.package.clone(),
            target: deps_map.target.clone(),
        })
        .collect())
}

/// Parses the Scala compiler log into the dependencies the build declares but no code uses.
pub fn parse_scalac_unused_dependencies(
    map: &[u8],
    log: &[u8],
) -> Result<Vec<UnusedDependency>, ParseError> {
    let tool = "scalac";
    let json = |err: serde_json::Error| ParseError::Json {
        detail: err.to_string(),
        tool,
    };
    let deps_map = read_map(tool, map)?;
    let scalac_log: ScalacLog = serde_json::from_slice(log).map_err(json)?;
    let bare = |label: &str| label.trim_start_matches('@').to_owned();
    let mut found = Vec::new();
    for diagnostic in scalac_log
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == SCALAC_UNUSED_DEP_CODE)
    {
        let Some(rest) = diagnostic.message.strip_prefix("Target '") else {
            continue;
        };
        let Some((label, _)) = rest.split_once('\'') else {
            continue;
        };
        let bare_label = bare(label);
        let Some(dep) = deps_map
            .deps
            .iter()
            .find(|dep| bare(&dep.label) == bare_label)
        else {
            continue;
        };
        let name = dep.label.rsplit(':').next().unwrap_or(&dep.label);
        found.push(UnusedDependency {
            crate_name: dep.label.clone(),
            dependency: name.to_owned(),
            package: deps_map.package.clone(),
            target: deps_map.target.clone(),
        });
    }
    Ok(found)
}

/// Parses the Scala compiler log into the dependencies the code uses but the target does not declare.
pub fn parse_scalac_missing_dependencies(
    map: &[u8],
    log: &[u8],
) -> Result<Vec<MissingDependency>, ParseError> {
    let tool = "scalac";
    let json = |err: serde_json::Error| ParseError::Json {
        detail: err.to_string(),
        tool,
    };
    let deps_map = read_map(tool, map)?;
    let scalac_log: ScalacLog = serde_json::from_slice(log).map_err(json)?;
    let bare = |label: &str| {
        let trimmed = label.trim_start_matches('@');
        trimmed
            .strip_suffix("_upstream")
            .unwrap_or(trimmed)
            .to_owned()
    };
    let mut labels = BTreeSet::new();
    for diagnostic in scalac_log
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == SCALAC_MISSING_DEP_CODE)
    {
        let Some((label, _)) = diagnostic
            .message
            .strip_prefix("Target '")
            .and_then(|rest| rest.split_once('\''))
        else {
            continue;
        };
        let bare_label = bare(label);
        if let Some(item) = deps_map
            .indirect
            .iter()
            .find(|item| bare(&item.label) == bare_label)
        {
            let _: bool = labels.insert(item.label.clone());
        }
    }
    Ok(labels
        .into_iter()
        .map(|label| MissingDependency {
            label,
            package: deps_map.package.clone(),
            target: deps_map.target.clone(),
        })
        .collect())
}

fn used_jars(bytes: &[u8]) -> Result<BTreeSet<String>, String> {
    const NOT_USED: [u64; 2] = [2, 3];
    let mut used = BTreeSet::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        let (field, wire, value) = next_field(&mut rest)?;
        if field != 1 || wire != 2 {
            continue;
        }
        let mut path = None;
        let mut kind = 0;
        let mut inner = value;
        while !inner.is_empty() {
            let (inner_field, inner_wire, inner_value) = next_field(&mut inner)?;
            match (inner_field, inner_wire) {
                (1, 2) => path = Some(String::from_utf8_lossy(inner_value).into_owned()),
                (2, 0) => kind = varint(inner_value)?.0,
                _ => {}
            }
        }
        if let Some(found_path) = path.filter(|_| !NOT_USED.contains(&kind)) {
            let _: bool = used.insert(config_free(&found_path));
        }
    }
    Ok(used)
}

fn next_field<'input>(rest: &mut &'input [u8]) -> Result<(u64, u64, &'input [u8]), String> {
    let (tag, used) = varint(rest)?;
    let (_, body) = split(rest, used)?;
    let (value, after) = match tag & 7 {
        0 => {
            let (_, len) = varint(body)?;
            body.split_at(len)
        }
        1 => split(body, 8)?,
        5 => split(body, 4)?,
        2 => {
            let (raw_len, prefix) = varint(body)?;
            let len = usize::try_from(raw_len)
                .map_err(|error| format!("length out of range: {error}"))?;
            let (_, tail) = split(body, prefix)?;
            split(tail, len)?
        }
        wire => return Err(format!("unsupported wire type {wire}")),
    };
    *rest = after;
    Ok((tag >> 3, tag & 7, value))
}

fn split(bytes: &[u8], len: usize) -> Result<(&[u8], &[u8]), String> {
    if bytes.len() < len {
        return Err("truncated jdeps file".to_owned());
    }
    Ok(bytes.split_at(len))
}

fn varint(bytes: &[u8]) -> Result<(u64, usize), String> {
    let mut value = 0u64;
    for (index, byte) in bytes.iter().enumerate().take(10) {
        value |= u64::from(byte & 0x7f) << (7 * index);
        if byte & 0x80 == 0 {
            return Ok((value, index + 1));
        }
    }
    Err("bad varint in jdeps file".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = r#"{"package":"p","target":"lib","label":"//p:lib"}
{"dep":"//a:used","jars":["a.jar"]}
{"dep":"//b:idle","jars":["b.jar"]}
{"dep":"//c:empty","jars":[]}"#;

    const INDIRECT_MAP: &str = r#"{"package":"p","target":"lib","label":"//p:lib_upstream"}
{"dep":"//a:direct","jars":["a.jar"]}
{"jar":"a.jar","label":"//a:direct"}
{"jar":"u.jar","label":"//u:used"}
{"jar":"u2.jar","label":"//u:used_upstream"}
{"jar":"i.jar","label":"//i:idle"}
{"jar":"own.jar","label":"//p:lib_upstream"}
{"known":"std.jar"}
{"jar":"std.jar","label":"//t:stdlib"}
"#;

    fn dependency(path: &str, kind: u8) -> Vec<u8> {
        let mut inner = vec![0x0a, u8::try_from(path.len()).expect("short path")];
        inner.extend(path.as_bytes());
        inner.extend([0x10, kind]);
        let mut out = vec![0x0a, u8::try_from(inner.len()).expect("short message")];
        out.extend(inner);
        out
    }

    #[test]
    fn names_the_dependency_whose_jar_is_not_used() {
        let mut jdeps = dependency("a.jar", 0);
        jdeps.extend(dependency("b.jar", 3));
        let found = parse_unused_dependencies("javac", MAP.as_bytes(), &jdeps).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].dependency, "idle");
        assert_eq!(found[0].target, "lib");
    }

    #[test]
    fn path_mapped_jdeps_match_the_unmapped_map() {
        let map = r#"{"package":"p","target":"lib","label":"//p:lib"}
{"dep":"//a:used","jars":["bazel-out/k8-fastbuild-ST-1/bin/a.jar"]}
{"dep":"//b:idle","jars":["bazel-out/k8-fastbuild-ST-1/bin/b.jar"]}"#;
        let mut jdeps = dependency("bazel-out/cfg/bin/a.jar", 0);
        jdeps.extend(dependency("bazel-out/cfg/bin/b.jar", 2));
        let found = parse_unused_dependencies("kotlinc", map.as_bytes(), &jdeps).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].dependency, "idle");
    }

    #[test]
    fn kotlin_marks_the_idle_jar_with_kind_two() {
        let mut jdeps = dependency("a.jar", 0);
        jdeps.extend(dependency("b.jar", 2));
        let found = parse_unused_dependencies("kotlinc", MAP.as_bytes(), &jdeps).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].dependency, "idle");
    }

    #[test]
    fn implicit_use_counts_and_other_fields_are_skipped() {
        let mut jdeps = vec![0x18, 0x01];
        jdeps.extend(dependency("a.jar", 0));
        jdeps.extend(dependency("b.jar", 1));
        let found = parse_unused_dependencies("javac", MAP.as_bytes(), &jdeps).unwrap();
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_truncated_jdeps_file_is_an_error() {
        assert!(
            parse_unused_dependencies("javac", MAP.as_bytes(), &[0x0a, 0x09, 0x01])
                .err()
                .is_some()
        );
        assert!(
            parse_unused_dependencies("javac", b"{", &[])
                .err()
                .is_some()
        );
        assert!(parse_unused_dependencies("javac", b"", &[]).err().is_some());
        let bad_line = format!("{MAP}\n{{\"other\":1}}");
        assert!(
            parse_unused_dependencies("javac", bad_line.as_bytes(), &[])
                .err()
                .is_some()
        );
    }

    #[test]
    fn used_indirect_jar_is_missing_once_per_label() {
        let mut jdeps = dependency("a.jar", 0);
        jdeps.extend(dependency("u.jar", 0));
        jdeps.extend(dependency("u2.jar", 1));
        jdeps.extend(dependency("i.jar", 2));
        let found = parse_missing_dependencies("kotlinc", INDIRECT_MAP.as_bytes(), &jdeps).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].label, "//u:used");
        assert_eq!(found[0].target, "lib");
    }

    #[test]
    fn jar_of_the_target_or_a_known_jar_is_not_missing() {
        let mut jdeps = dependency("own.jar", 0);
        jdeps.extend(dependency("std.jar", 0));
        let found = parse_missing_dependencies("javac", INDIRECT_MAP.as_bytes(), &jdeps).unwrap();
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn jar_of_a_direct_dep_or_export_is_not_missing() {
        let jdeps = dependency("a.jar", 0);
        let found = parse_missing_dependencies("javac", INDIRECT_MAP.as_bytes(), &jdeps).unwrap();
        assert!(found.is_empty(), "{found:?}");
        let actual = parse_missing_dependencies("javac", MAP.as_bytes(), &jdeps).unwrap();
        assert!(actual.is_empty(), "{actual:?}");
    }

    fn scalac_log(entries: &[(&str, &str)]) -> Vec<u8> {
        let items: Vec<String> = entries
            .iter()
            .map(|pair| { let code = &pair.0; let message = &pair.1;
                format!(
                    r#"{{"file":"","line":0,"column":0,"severity":"warning","code":"{code}","message":"{message}"}}"#
                )
            })
            .collect();
        format!(
            r#"{{"tool":"scalac","exit":0,"diagnostics":[{}]}}"#,
            items.join(",")
        )
        .into_bytes()
    }

    #[test]
    fn scalac_warning_names_the_dependency_through_the_map() {
        let log = scalac_log(&[(
            "scalac.unused.dep",
            "Target '@@//b:idle' is specified as a dependency to //p:lib but isn't used",
        )]);
        let found = parse_scalac_unused_dependencies(MAP.as_bytes(), &log).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].dependency, "idle");
        assert_eq!(found[0].target, "lib");
    }

    #[test]
    fn scalac_missing_warning_names_the_indirect_label() {
        let map = r#"{"package":"p","target":"lib","label":"//p:lib"}
{"jar":"t.jar","label":"@@//b:transitive"}"#;
        let log = scalac_log(&[
            (
                "scalac.missing.dep",
                "Target '@@//b:transitive' is used but isn't explicitly declared, please add it to the deps.",
            ),
            (
                "scalac.missing.dep",
                "Target '//z:other' is used but isn't explicitly declared, please add it to the deps.",
            ),
        ]);
        let found = parse_scalac_missing_dependencies(map.as_bytes(), &log).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].label, "@@//b:transitive");
        assert_eq!(found[0].target, "lib");
    }

    #[test]
    fn scalac_label_outside_the_map_is_ignored() {
        let log = scalac_log(&[(
            "scalac.unused.dep",
            "Target '//z:other' is specified as a dependency to //p:lib but isn't used",
        )]);
        let actual = parse_scalac_unused_dependencies(MAP.as_bytes(), &log).unwrap();
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn scalac_other_warnings_are_ignored() {
        let log = scalac_log(&[("scalac", "Target '//b:idle' is something else")]);
        let actual = parse_scalac_unused_dependencies(MAP.as_bytes(), &log).unwrap();
        assert!(actual.is_empty(), "{actual:?}");
    }
}
