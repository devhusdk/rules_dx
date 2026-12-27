extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::iter;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use dx_module_bazel::{Call, ModuleFile, Value};
use serde_json::{Map, json};

type GoSdk = (String, BTreeMap<String, (String, String)>);

struct Dep<'module> {
    dev: bool,
    version: Option<&'module str>,
}

fn at(call: &Call, message: &str) -> String {
    format!("MODULE.bazel:{}: {message}", call.line)
}

fn patch_path(label: &str) -> Option<String> {
    let (package, file) = label
        .strip_prefix("@rules_dx")
        .unwrap_or(label)
        .strip_prefix("//patches/")?
        .split_once(':')?;
    file.strip_suffix(".patch")
        .map(|stem| format!("{package}/{stem}.patch"))
}

fn text<'call>(call: &'call Call, key: &str) -> Result<Option<&'call str>, String> {
    call.arg(key)
        .map(|value| {
            value
                .as_str_literal()
                .map(|literal| literal.value.as_str())
                .ok_or_else(|| at(call, &format!("{key} must be a literal")))
        })
        .transpose()
}

fn collect(call: &Call, value: &Value, found: &mut BTreeSet<String>) -> Result<(), String> {
    match *value {
        Value::Str(ref literal) => found.extend(patch_path(&literal.value)),
        Value::List(ref items) => {
            for item in items {
                collect(call, item, found)?;
            }
        }
        Value::Dict(ref entries) => {
            for entry in entries {
                collect(call, &entry.1, found)?;
            }
        }
        Value::Computed { .. } | Value::Ident(_) | Value::Int(_) => {
            return Err(at(call, "patches must be a literal"));
        }
    }
    Ok(())
}

fn patches(call: &Call, module: &str) -> Result<Vec<String>, String> {
    let Some(value) = call.arg("patches") else {
        return Ok(Vec::new());
    };
    value
        .as_list()
        .ok_or_else(|| at(call, "patches must be a literal"))?
        .iter()
        .map(|item| {
            let label = item
                .as_str_literal()
                .ok_or_else(|| at(call, "patches must be a literal"))?;
            patch_path(&label.value).ok_or_else(|| {
                at(
                    call,
                    &format!(
                        "{module} gets {}, which dx generate cannot copy: put the patch in patches/<module>/",
                        label.value
                    ),
                )
            })
        })
        .collect()
}

fn deps(module: &ModuleFile) -> Result<BTreeMap<&str, Dep<'_>>, String> {
    let mut found = BTreeMap::new();
    for call in module.calls_named("bazel_dep") {
        if let Some(name) = text(call, "name")? {
            let dep = Dep {
                dev: call.arg("dev_dependency").and_then(Value::as_ident) == Some("True"),
                version: text(call, "version")?,
            };
            let _previous = found.insert(name, dep);
        }
    }
    Ok(found)
}

fn extension_host<'module>(module: &'module ModuleFile, binding: &str) -> Option<&'module str> {
    module
        .calls_named("use_extension")
        .find(|call| call.binding.as_deref() == Some(binding))?
        .positional
        .first()?
        .as_str_literal()?
        .value
        .strip_prefix('@')?
        .split_once("//")
        .map(|label| label.0)
}

fn go_sdk(module: &ModuleFile) -> Result<GoSdk, String> {
    let call = module
        .calls()
        .iter()
        .find(|call| {
            call.name
                .strip_suffix(".download")
                .and_then(|binding| extension_host(module, binding))
                == Some("rules_go")
        })
        .ok_or("MODULE.bazel downloads no Go SDK")?;
    let version = text(call, "version")?.ok_or_else(|| at(call, "the Go SDK has no version"))?;
    let mut archives = BTreeMap::new();
    for entry in call
        .arg("sdks")
        .and_then(Value::as_dict)
        .ok_or_else(|| at(call, "sdks must be a literal"))?
    {
        let platform = literals(call, "sdks", iter::once(&entry.0))?.concat();
        let items = entry
            .1
            .as_list()
            .ok_or_else(|| at(call, "sdks must be a literal"))?;
        let [archive, sha] = literals(call, "sdks", items.iter())?[..] else {
            return Err(at(
                call,
                &format!("{platform} needs an archive and its hash"),
            ));
        };
        let _previous = archives.insert(platform, (archive.to_owned(), sha.to_owned()));
    }
    Ok((version.to_owned(), archives))
}

fn row(
    call: &Call,
    name: &str,
    version: Option<&str>,
    opt_in: bool,
) -> Result<Option<serde_json::Value>, String> {
    let applied = patches(call, name)?;
    let Some(pinned) = version else {
        return if applied.is_empty() {
            Ok(None)
        } else {
            Err(at(call, &format!("{name} is patched but has no version")))
        };
    };
    let strip = call.arg("patch_strip").map_or(Ok(0), |value| {
        value
            .as_int()
            .ok_or_else(|| at(call, "patch_strip must be a literal"))
    })?;
    let mut keys = Map::new();
    let _name = keys.insert("name".to_owned(), json!(name));
    if opt_in {
        let _opt_in = keys.insert("opt_in".to_owned(), json!(true));
    }
    if strip != 0 {
        let _strip = keys.insert("patch_strip".to_owned(), json!(strip));
    }
    let _patches = keys.insert("patches".to_owned(), json!(applied));
    let _version = keys.insert("version".to_owned(), json!(pinned));
    Ok(Some(serde_json::Value::Object(keys)))
}

fn literals<'call>(
    call: &'call Call,
    key: &str,
    values: impl Iterator<Item = &'call Value>,
) -> Result<Vec<&'call str>, String> {
    values
        .map(|value| {
            value
                .as_str_literal()
                .map(|literal| literal.value.as_str())
                .ok_or_else(|| at(call, &format!("{key} must be a literal")))
        })
        .collect()
}

fn pruned(call: &Call) -> Result<Option<serde_json::Value>, String> {
    let (Some(paths), Some(value)) = (call.arg("dropped"), call.arg("patches")) else {
        return Ok(None);
    };
    let items = paths
        .as_list()
        .ok_or_else(|| at(call, "dropped must be a literal"))?;
    let files = call.arg("files").map_or(Ok(&[][..]), |found| {
        found
            .as_dict()
            .ok_or_else(|| at(call, "files must be a literal"))
    })?;
    let mut written = literals(call, "files", files.iter().map(|entry| &entry.0))?;
    if call.arg("build").is_some() {
        written.push("BUILD.bazel");
    }
    let labels = value
        .as_list()
        .ok_or_else(|| at(call, "patches must be a literal"))?;
    let applied: Vec<String> = literals(call, "patches", labels.iter())?
        .into_iter()
        .filter_map(patch_path)
        .collect();
    Ok(Some(json!({
        "dropped": literals(call, "dropped", items.iter())?,
        "name": text(call, "name")?,
        "patches": applied,
        "written": written,
    })))
}

fn module_patches(module: &ModuleFile) -> Result<serde_json::Value, String> {
    let deps = deps(module)?;
    let mut applied = BTreeSet::new();
    let mut archives = Vec::new();
    let mut overrides = Vec::new();
    let mut runtimes = BTreeSet::new();
    let mut tags = Vec::new();
    for call in module.calls() {
        if let Some(value) = call.arg("patches") {
            collect(call, value, &mut applied)?;
        }
        archives.extend(pruned(call)?);
        if !call.name.contains('.') && call.name.ends_with("_override") {
            let name = text(call, "module_name")?
                .ok_or_else(|| at(call, &format!("{} has no module_name", call.name)))?;
            if call.arg("patch_cmds").is_some() {
                return Err(at(
                    call,
                    &format!("the {name} override has patch_cmds, which consumers cannot get"),
                ));
            }
            let dep = deps.get(name);
            let resolved = dep.and_then(|found| found.version);
            let version = text(call, "version")?.or(resolved);
            overrides.extend(row(call, name, version, dep.is_none_or(|found| found.dev))?);
        } else if let Some(name) = call.name.strip_suffix(".patch") {
            let version = extension_host(module, name)
                .and_then(|host| deps.get(host))
                .and_then(|host| host.version);
            tags.extend(row(call, name, version, false)?);
        } else if call.name.ends_with(".prebuilt_runtimes") {
            runtimes.extend(patches(call, &call.name)?);
        }
    }
    Ok(json!({
        "applied": applied,
        "overrides": overrides,
        "pruned": archives,
        "runtimes": runtimes,
        "tags": tags,
    }))
}

fn items<'value>(
    value: &'value serde_json::Value,
    key: &str,
) -> impl Iterator<Item = &'value serde_json::Value> {
    value
        .get(key)
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
}

fn string<'value>(value: &'value serde_json::Value, key: &str) -> &'value str {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
}

fn root_only(patch: &str, content: &str) -> Result<bool, String> {
    let mut in_diff = false;
    let mut root = false;
    for line in content.lines() {
        in_diff |= line.starts_with("--- ") || line.starts_with("diff ");
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if in_diff {
            if key.trim_end().eq_ignore_ascii_case("Scope") {
                return Err(format!(
                    "patches/{patch}: {line:?} is below the start of the diff; move it above"
                ));
            }
            continue;
        }
        match key {
            "Upstream" | "Why" => {}
            "Scope" if value.trim() == "root" => root = true,
            "Scope" => {
                return Err(format!(
                    "patches/{patch}: the only Scope is root, not {:?}",
                    value.trim()
                ));
            }
            _ if !key.trim().contains(char::is_whitespace) => {
                return Err(format!(
                    "patches/{patch}: {key:?} is not a header; use Upstream, Why or Scope"
                ));
            }
            _ => {}
        }
    }
    Ok(root)
}

fn root_only_patches(
    found: &serde_json::Value,
    texts: &BTreeMap<String, String>,
) -> Result<BTreeSet<String>, String> {
    let copied: BTreeSet<&str> = items(found, "overrides")
        .flat_map(|entry| items(entry, "patches"))
        .filter_map(serde_json::Value::as_str)
        .collect();
    let mut root = BTreeSet::new();
    for (patch, content) in texts {
        if root_only(patch, content)? {
            if !copied.contains(patch.as_str()) {
                return Err(format!(
                    "patches/{patch}: Scope: root works only for a patch of a module override in MODULE.bazel"
                ));
            }
            let _new = root.insert(patch.clone());
        }
    }
    Ok(root)
}

fn quoted(content: &str) -> String {
    format!("\"{}\"", content.escape_default())
}

fn user_patches_rs(
    found: &serde_json::Value,
    go_sdk: &GoSdk,
    texts: &BTreeMap<String, String>,
) -> Result<String, String> {
    let root = root_only_patches(found, texts)?;
    let runtimes: BTreeSet<&str> = items(found, "runtimes")
        .filter_map(serde_json::Value::as_str)
        .collect();
    let mut modules = Vec::new();
    for entry in items(found, "overrides") {
        let mut listed = items(entry, "patches")
            .filter_map(serde_json::Value::as_str)
            .peekable();
        if listed.peek().is_none() {
            continue;
        }
        let mut shipped = Vec::new();
        for patch in listed {
            let content = texts.get(patch).ok_or_else(|| {
                format!("MODULE.bazel names patches/{patch}, which does not exist")
            })?;
            if !root.contains(patch) {
                let file = patch.rsplit_once('/').map_or(patch, |path| path.1);
                shipped.push(format!(
                    "Patch {{ file: {}, runtimes: {}, text: {} }}",
                    quoted(file),
                    runtimes.contains(patch),
                    quoted(content)
                ));
            }
        }
        modules.push(format!(
            "Module {{ name: {}, opt_in: {}, patch_strip: {}, patches: &[{}], version: {} }}",
            quoted(string(entry, "name")),
            entry.get("opt_in").is_some(),
            entry
                .get("patch_strip")
                .map_or_else(|| "0".to_owned(), ToString::to_string),
            shipped.join(", "),
            quoted(string(entry, "version")),
        ));
    }
    let (go_version, archives) = go_sdk;
    let sdks: Vec<String> = archives
        .iter()
        .map(|(platform, (archive, sha))| {
            format!(
                "({}, {}, {})",
                quoted(platform),
                quoted(archive),
                quoted(sha)
            )
        })
        .collect();
    Ok(format!(
        "pub const MODULES: &[Module] = &[{}];

pub const GO_SDK_VERSION: &str = {};

pub const GO_SDKS: &[(&str, &str, &str)] = &[{}];

#[derive(Clone, Copy, Debug)]
pub struct Patch {{
    pub file: &'static str,
    pub runtimes: bool,
    pub text: &'static str,
}}

#[derive(Clone, Copy, Debug)]
pub struct Module {{
    pub name: &'static str,
    pub opt_in: bool,
    pub patch_strip: u32,
    pub patches: &'static [Patch],
    pub version: &'static str,
}}
",
        modules.join(", "),
        quoted(go_version),
        sdks.join(", "),
    ))
}

fn read_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn read_patches(dir: &Path) -> Result<BTreeMap<String, String>, String> {
    let entries = |path: &Path| -> Result<Vec<PathBuf>, String> {
        fs::read_dir(path)
            .and_then(|found| found.map(|entry| entry.map(|item| item.path())).collect())
            .map_err(|error| format!("{}: {error}", path.display()))
    };
    let mut texts = BTreeMap::new();
    for package in entries(dir)?.iter().filter(|path| path.is_dir()) {
        for file in entries(package)? {
            if file
                .extension()
                .is_some_and(|extension| extension == "patch")
            {
                let name = [package, &file]
                    .map(|path| path.file_name().unwrap_or_default().to_string_lossy())
                    .join("/");
                let _new = texts.insert(name, read_file(&file)?);
            }
        }
    }
    Ok(texts)
}

fn run(args: &[String]) -> Result<(), String> {
    let [module_path, patches_build, json_out, rust_out] = args else {
        return Err(
            "usage: module_patches <MODULE.bazel> <patches/BUILD.bazel> <out.json> <out.rs>"
                .to_owned(),
        );
    };
    let source = read_file(Path::new(module_path))?;
    let module = ModuleFile::parse(&source).map_err(|error| format!("MODULE.bazel: {error}"))?;
    let sdk = go_sdk(&module)?;
    let texts = read_patches(&Path::new(patches_build).with_file_name(""))?;
    let found = module_patches(&module)?;
    let rust = user_patches_rs(&found, &sdk, &texts)?;
    for (out, content) in [(json_out, format!("{found:#}\n")), (rust_out, rust)] {
        fs::write(out, content).map_err(|error| format!("{out}: {error}"))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _written = writeln!(io::stderr(), "module_patches: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODULE: &str = r#"
bazel_dep(name = "bar", version = "3.0")

single_version_override(
    module_name = "foo",
    patch_strip = 1,
    patches = [
        "//patches/foo:a.patch",
        "//patches/foo:b.patch",
    ],
    version = "2.0",
)

single_version_override(
    module_name = "bar",
    patches = ["//patches/bar:c.patch"],
)

single_version_override(
    module_name = "baz",
    version = "1.0",
)
"#;

    const BAR_PATCHES: &str = r#"["//patches/bar:c.patch"]"#;

    fn read(source: &str) -> Result<serde_json::Value, String> {
        module_patches(&ModuleFile::parse(source).expect("parse"))
    }

    fn good(source: &str) -> serde_json::Value {
        read(source).expect("patches")
    }

    fn error(source: &str) -> String {
        read(source).expect_err("refused")
    }

    #[test]
    fn overrides_keep_file_order_and_leave_out_default_keys() {
        assert_eq!(
            good(MODULE),
            json!({
                "applied": ["bar/c.patch", "foo/a.patch", "foo/b.patch"],
                "overrides": [
                    {
                        "name": "foo",
                        "opt_in": true,
                        "patch_strip": 1,
                        "patches": ["foo/a.patch", "foo/b.patch"],
                        "version": "2.0",
                    },
                    {"name": "bar", "patches": ["bar/c.patch"], "version": "3.0"},
                    {"name": "baz", "opt_in": true, "patches": [], "version": "1.0"},
                ],
                "pruned": [],
                "runtimes": [],
                "tags": [],
            })
        );
    }

    fn rust(texts: &[(&str, &str)]) -> Result<String, String> {
        let archives = [(
            "linux_amd64".to_owned(),
            ("go.tar.gz".to_owned(), "abc".to_owned()),
        )];
        let sdk = ("1.2".to_owned(), BTreeMap::from(archives));
        let mut patches = BTreeMap::from(
            ["foo/a.patch", "foo/b.patch", "bar/c.patch"]
                .map(|patch| (patch.to_owned(), String::new())),
        );
        patches.extend(
            texts
                .iter()
                .map(|&(patch, content)| (patch.to_owned(), content.to_owned())),
        );
        user_patches_rs(&good(MODULE), &sdk, &patches)
    }

    #[test]
    fn the_rust_source_holds_every_patch_but_the_root_only_ones() {
        let source = rust(&[
            ("foo/a.patch", "Scope: root\n--- a/x\n"),
            ("foo/b.patch", "Why: \"é\"\n--- a/x\n+Scope: root\n"),
            ("bar/c.patch", "c\r\n"),
        ])
        .expect("source");
        let (constants, _types) = source.split_once("\n\n#[derive").expect("types");
        assert_eq!(
            constants,
            r#"pub const MODULES: &[Module] = &[Module { name: "foo", opt_in: true, patch_strip: 1, patches: &[Patch { file: "b.patch", runtimes: false, text: "Why: \"\u{e9}\"\n--- a/x\n+Scope: root\n" }], version: "2.0" }, Module { name: "bar", opt_in: false, patch_strip: 0, patches: &[Patch { file: "c.patch", runtimes: false, text: "c\r\n" }], version: "3.0" }];

pub const GO_SDK_VERSION: &str = "1.2";

pub const GO_SDKS: &[(&str, &str, &str)] = &[("linux_amd64", "go.tar.gz", "abc")];"#
        );
    }

    #[test]
    fn the_go_sdk_is_the_one_module_bazel_downloads() {
        let sdk = |tag: &str| {
            let source = format!(
                "other = use_extension(\"@foo//:foo.bzl\", \"foo\")\nother.download(version = \"9\")\ngo = use_extension(\"@rules_go//go:extensions.bzl\", \"go_sdk\")\n{tag}"
            );
            go_sdk(&ModuleFile::parse(&source).expect("parse"))
        };
        let archive = ("go.tar.gz".to_owned(), "abc".to_owned());
        assert_eq!(
            sdk(
                "go.download(sdks = {\"linux_amd64\": [\"go.tar.gz\", \"abc\"]}, version = \"1.2\")\n"
            ),
            Ok((
                "1.2".to_owned(),
                BTreeMap::from([("linux_amd64".to_owned(), archive)])
            ))
        );
        assert_eq!(sdk(""), Err("MODULE.bazel downloads no Go SDK".to_owned()));
        assert_eq!(
            sdk("go.download(sdks = {\"linux_amd64\": [\"go.tar.gz\"]}, version = \"1.2\")\n"),
            Err("MODULE.bazel:4: linux_amd64 needs an archive and its hash".to_owned())
        );
    }

    #[test]
    fn a_patch_of_the_prebuilt_runtimes_tag_is_marked() {
        let tagged = format!(
            "{MODULE}\nfoo = use_extension(\"@foo//:foo.bzl\", \"foo\")\nfoo.prebuilt_runtimes(patches = [\"//patches/foo:a.patch\"])\n"
        );
        let texts = ["foo/a.patch", "foo/b.patch", "bar/c.patch"]
            .map(|patch| (patch.to_owned(), String::new()));
        let source = user_patches_rs(
            &good(&tagged),
            &("1.2".to_owned(), BTreeMap::new()),
            &BTreeMap::from(texts),
        )
        .expect("source");
        for (file, marked) in [("a.patch", true), ("b.patch", false), ("c.patch", false)] {
            let patch = format!("Patch {{ file: \"{file}\", runtimes: {marked}, text: \"\" }}");
            assert!(source.contains(&patch), "no {patch} in {source}");
        }
    }

    #[test]
    fn a_module_with_only_root_only_patches_keeps_its_version() {
        let source = rust(&[("bar/c.patch", "Scope: root\n")]).expect("source");
        assert!(
            source.contains(
                r#"Module { name: "bar", opt_in: false, patch_strip: 0, patches: &[], version: "3.0" }"#
            ),
            "{source}"
        );
    }

    #[test]
    fn a_header_that_is_not_known_is_refused() {
        for (content, problem) in [
            ("Scope: rot\n", r#"the only Scope is root, not "rot""#),
            (
                "scope: root\n",
                r#""scope" is not a header; use Upstream, Why or Scope"#,
            ),
            (
                "Scopes: root\n",
                r#""Scopes" is not a header; use Upstream, Why or Scope"#,
            ),
            (
                " Scope : root\n",
                r#"" Scope " is not a header; use Upstream, Why or Scope"#,
            ),
            (
                "Upstream: o/r#1\ndiff --git a/x b/x\nScope: root\n--- a/x\n",
                r#""Scope: root" is below the start of the diff; move it above"#,
            ),
            (
                "--- a/x\n+++ b/x\nscope: root\n",
                r#""scope: root" is below the start of the diff; move it above"#,
            ),
        ] {
            assert_eq!(
                rust(&[("foo/a.patch", content)]),
                Err(format!("patches/foo/a.patch: {problem}"))
            );
        }
    }

    #[test]
    fn header_prose_and_diff_lines_are_not_header_keys() {
        for content in [
            "Upstream: o/r#1\nWhy: x\nmore words: y\n--- a/x\n",
            "Why: x\n--- a/x\n+++ b/x\n Scope: root\n-Scope: root\n",
        ] {
            assert_eq!(root_only("foo/a.patch", content), Ok(false), "{content}");
        }
    }

    #[test]
    fn root_scope_is_refused_on_a_patch_that_no_override_applies() {
        assert_eq!(
            rust(&[("rules_rust/x.patch", "Scope: root\n")]),
            Err("patches/rules_rust/x.patch: Scope: root works only for a patch of a module override in MODULE.bazel".to_owned())
        );
    }

    #[test]
    fn a_patch_without_a_file_is_refused() {
        let archives = ("1.2".to_owned(), BTreeMap::new());
        assert_eq!(
            user_patches_rs(&good(MODULE), &archives, &BTreeMap::new()),
            Err("MODULE.bazel names patches/foo/a.patch, which does not exist".to_owned())
        );
    }

    #[test]
    fn a_dev_dependency_is_opt_in() {
        let source = MODULE.replace(
            "version = \"3.0\")",
            "version = \"3.0\", dev_dependency = True)",
        );
        assert_eq!(good(&source)["overrides"][1]["opt_in"], json!(true));
    }

    #[test]
    fn an_archive_override_takes_the_version_of_its_bazel_dep() {
        let source = r#"
bazel_dep(name = "pin", version = "4.0")
archive_override(
    module_name = "pin",
    patches = ["//patches/pin:a.patch"],
    urls = ["https://example.com/pin.tar.gz"],
)
"#;
        assert_eq!(
            good(source)["overrides"],
            json!([{"name": "pin", "patches": ["pin/a.patch"], "version": "4.0"}])
        );
    }

    #[test]
    fn a_rules_dx_label_and_a_named_list_read_like_the_plain_label() {
        let labelled = MODULE.replace("\"//patches/bar", "\"@rules_dx//patches/bar");
        assert_eq!(good(&labelled), good(MODULE));
        let named = format!(
            "BAR_PATCHES = {BAR_PATCHES}\n{}",
            MODULE.replace(BAR_PATCHES, "BAR_PATCHES")
        );
        assert_eq!(good(&named), good(MODULE));
    }

    #[test]
    fn a_tag_takes_the_version_of_the_module_hosting_its_extension() {
        let source = r#"
bazel_dep(name = "host", version = "0.3")
foo = use_extension("@host//:foo.bzl", "foo")
foo.patch(patches = ["//patches/foo:a.patch"], strip = 1)
"#;
        let found = good(source);
        assert_eq!(
            found["tags"],
            json!([{"name": "foo", "patches": ["foo/a.patch"], "version": "0.3"}])
        );
        assert_eq!(found["overrides"], json!([]));
        assert_eq!(
            error(&source.replace("@host//", "@other//")),
            "MODULE.bazel:4: foo is patched but has no version"
        );
    }

    #[test]
    fn repository_patches_are_applied_from_lists_and_dicts() {
        let source = r#"
dx_pins.archive(name = "a", patches = ["@rules_dx//patches/a:x.patch", "//other:y.patch"])
crate.annotation(patches = {"b": ["//patches/b:z.patch"]})
go_deps.module_override(patches = ["//patches/c:w.patch"], path = "example.com/c")
"#;
        let found = good(source);
        assert_eq!(
            found["applied"],
            json!(["a/x.patch", "b/z.patch", "c/w.patch"])
        );
        assert_eq!(found["overrides"], json!([]));
    }

    #[test]
    fn a_patched_archive_lists_the_paths_it_drops_and_writes() {
        let source = r#"
dx_pins.archive(
    name = "a",
    build = "//a:a.BUILD.bazel",
    dropped = ["BUILD.bazel", "docs"],
    files = {"lib/BUILD.bazel": "//a:lib.BUILD.bazel"},
    patches = [
        "//patches/a:y.patch",
        "//patches/a:x_test.patch",
    ],
)
dx_pins.archive(name = "b", dropped = ["docs"])
dx_pins.archive(name = "c", patches = ["//patches/c:y.patch"])
"#;
        assert_eq!(
            good(source)["pruned"],
            json!([{
                "dropped": ["BUILD.bazel", "docs"],
                "name": "a",
                "patches": ["a/y.patch", "a/x_test.patch"],
                "written": ["lib/BUILD.bazel", "BUILD.bazel"],
            }])
        );
        assert_eq!(
            error(&source.replace("[\"BUILD.bazel\", \"docs\"]", "DROPPED")),
            "MODULE.bazel:2: dropped must be a literal"
        );
    }

    #[test]
    fn what_consumers_cannot_get_names_its_line() {
        let computed = MODULE.replace(BAR_PATCHES, "BAR_PATCHES");
        assert_eq!(
            error(&computed),
            "MODULE.bazel:14: patches must be a literal"
        );
        let outside = MODULE.replace("//patches/bar:c.patch", "//third_party:c.patch");
        assert_eq!(
            error(&outside),
            "MODULE.bazel:14: bar gets //third_party:c.patch, which dx generate cannot copy: put the patch in patches/<module>/"
        );
        let cmds = MODULE.replace("patch_strip = 1", "patch_cmds = [\"x\"]");
        assert_eq!(
            error(&cmds),
            "MODULE.bazel:4: the foo override has patch_cmds, which consumers cannot get"
        );
        let strip = MODULE.replace("patch_strip = 1", "patch_strip = STRIP");
        assert_eq!(
            error(&strip),
            "MODULE.bazel:4: patch_strip must be a literal"
        );
        let unpinned = MODULE.replace("bazel_dep(name = \"bar\", version = \"3.0\")", "");
        assert_eq!(
            error(&unpinned),
            "MODULE.bazel:14: bar is patched but has no version"
        );
    }
}
