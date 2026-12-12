use crate::compose;
use std::fs;
use std::path::Path;

pub const CONSUMER_MAVEN_LOCK_ENV: &str = "DX_CONSUMER_MAVEN_LOCK";

pub const RULES_DX_FLAGS: &[(&str, bool)] = &[
    ("validate", true),
    ("clippy_output_diagnostics", false),
    ("rustc_output_diagnostics", false),
];

const SEED_LOCK_KEPT: &[&str] = &[
    "lockFileVersion",
    "registryFileHashes",
    "selectedYankedVersions",
    "facts",
    "factsVersions",
];

#[must_use]
#[inline]
pub fn consumer_maven(lock: &str) -> String {
    format!(
        r#"maven = use_extension("@rules_jvm_external//:extensions.bzl", "maven")
maven.install(
    artifacts = ["com.google.guava:guava:32.0.1-jre"],
    fail_if_repin_required = True,
    known_contributing_modules = ["protobuf", "rules_dx"],
    lock_file = "//:{lock}",
    repositories = ["https://repo1.maven.org/maven2"],
)
use_repo(maven, "maven")
"#
    )
}

#[must_use]
#[inline]
pub fn rules_dx_module(attrs: &str, body: &str) -> String {
    format!("module(name = \"fixture\", repo_name = \"rules_dx\"{attrs})\n{body}")
}

#[inline]
pub fn seed_lock_json(lock: &str) -> Result<String, String> {
    let parsed: serde_json::Value =
        serde_json::from_str(lock).map_err(|error| format!("MODULE.bazel.lock: {error}"))?;
    let serde_json::Value::Object(map) = parsed else {
        return Err("MODULE.bazel.lock: not a JSON object".to_owned());
    };
    if !map.contains_key("lockFileVersion") {
        return Err("MODULE.bazel.lock: no lockFileVersion".to_owned());
    }
    if map
        .get("facts")
        .and_then(serde_json::Value::as_object)
        .is_none_or(serde_json::Map::is_empty)
    {
        return Err("MODULE.bazel.lock: no extension facts to seed".to_owned());
    }
    let mut seeded = serde_json::Map::new();
    for (key, value) in map {
        let kept = if SEED_LOCK_KEPT.contains(&key.as_str()) {
            value
        } else if value.is_array() {
            serde_json::Value::Array(Vec::new())
        } else {
            serde_json::Value::Object(serde_json::Map::new())
        };
        seeded.extend([(key, kept)]);
    }
    let mut text = serde_json::to_string_pretty(&serde_json::Value::Object(seeded))
        .map_err(|error| format!("MODULE.bazel.lock: {error}"))?;
    text.push('\n');
    Ok(text)
}

#[track_caller]
#[inline]
pub fn seed_rules_dx_lock(root: &Path, rules: &Path) {
    let source = rules.join("MODULE.bazel.lock");
    let lock = fs::read_to_string(&source).unwrap_or_else(|error| {
        panic!(
            "{}: {error}; add //:module_srcs to the test's data",
            source.display()
        )
    });
    let seeded =
        seed_lock_json(&lock).unwrap_or_else(|error| panic!("{}: {error}", source.display()));
    let target = root.join("MODULE.bazel.lock");
    fs::write(&target, seeded)
        .unwrap_or_else(|error| panic!("write {}: {error}", target.display()));
}

#[track_caller]
#[inline]
pub fn write_rules_dx_config(root: &Path) {
    let dir = root.join("config");
    fs::create_dir_all(&dir).unwrap_or_else(|error| panic!("mkdir {}: {error}", dir.display()));
    let flags = "def _impl(_ctx):\n    return []\n\nbool_flag = rule(implementation = _impl, build_setting = config.bool(flag = True))\n";
    let mut build = String::from("load(\":flags.bzl\", \"bool_flag\")\n");
    for &(name, default) in RULES_DX_FLAGS {
        let literal = if default { "True" } else { "False" };
        build.extend([format!(
            "\nbool_flag(name = \"{name}\", build_setting_default = {literal})\n"
        )]);
    }
    for (file, text) in [("flags.bzl", flags), ("BUILD.bazel", build.as_str())] {
        fs::write(dir.join(file), text).unwrap_or_else(|error| panic!("write {file}: {error}"));
    }
}

#[must_use]
#[inline]
pub fn consumer_module(rules: &Path, version: &str, extra: &str) -> String {
    format!(
        "module(name = \"consumer\")\n\nbazel_dep(name = \"rules_dx\", version = \"{version}\")\n{}{extra}",
        compose::rules_dx_override(rules)
    )
}
