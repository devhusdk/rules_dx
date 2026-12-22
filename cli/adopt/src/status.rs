use std::env::consts::{ARCH, OS};
use std::env::var_os;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use dx_error::docs_url;
use dx_host_env::Arch;
use dx_module_bazel::{LoadError, ModuleFile, Value, include_rel, load_with_includes};
use dx_path::host::Os;
use dx_path_resolve::lookup::find_in;
use dx_platforms::{HOST_PLATFORMS, UNSUPPORTED_HOSTS};
use dx_preset::{PRESET_BAZEL_PIN, PRESET_BAZEL_VERSION, workspace_import};
use dx_process_core::host::host_arch;
use dx_semver::Version;
use dx_versions::{
    RULES_RS_VERSION as CONSUMER_RULES_RS_VERSION, RUST_VERSION as CONSUMER_RUST_VERSION,
};

use super::preflight::preflight;
use super::scaffold::is_older_dx_bazel_pin;
use super::{MODULE_VERSION, read_module_dependency, render_consumer_module_setup};
use crate::AdoptError;
use crate::module_pin::read_listed;
use crate::version::version_move_hint;

const LANGUAGE_TOOLCHAINS: &[LanguageToolchain] = &[
    LanguageToolchain {
        language: "python",
        bzl_suffix: "@rules_python//python/extensions:python.bzl",
        extension: "python",
        tag: "toolchain",
        attribute: Some("python_version"),
    },
    LanguageToolchain {
        language: "go",
        bzl_suffix: "@rules_go//go:extensions.bzl",
        extension: "go_sdk",
        tag: "download",
        attribute: Some("version"),
    },
    LanguageToolchain {
        language: "node",
        bzl_suffix: "@rules_nodejs//nodejs:extensions.bzl",
        extension: "node",
        tag: "toolchain",
        attribute: Some("node_version"),
    },
    LanguageToolchain {
        language: "jdk",
        bzl_suffix: "@rules_java//java:extensions.bzl",
        extension: "toolchains",
        tag: "toolchains",
        attribute: None,
    },
    LanguageToolchain {
        language: "dotnet",
        bzl_suffix: "//dotnet:extensions.bzl",
        extension: "dotnet",
        tag: "toolchain",
        attribute: Some("dotnet_version"),
    },
    LanguageToolchain {
        language: "swift",
        bzl_suffix: "@rules_swift//swift:extensions.bzl",
        extension: "swift",
        tag: "toolchain",
        attribute: Some("swift_version"),
    },
];

struct LanguageToolchain {
    attribute: Option<&'static str>,
    bzl_suffix: &'static str,
    extension: &'static str,
    language: &'static str,
    tag: &'static str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StatusCheck {
    pub detail: String,
    pub hint: String,
    pub name: String,
    pub status: String,
}

#[must_use]
#[inline]
pub fn render_status_text(checks: &[StatusCheck]) -> String {
    checks
        .iter()
        .map(|item| {
            format!(
                "{}: {} ({}) hint: {}",
                item.name, item.status, item.detail, item.hint
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn check(name: &str, status: &str, detail: String, hint: &str) -> StatusCheck {
    StatusCheck {
        name: name.to_owned(),
        status: status.to_owned(),
        detail,
        hint: hint.to_owned(),
    }
}

fn on_path(names: &[&str], path: Option<OsString>) -> Option<String> {
    let found = find_in(&path?, names)?;
    Some(found.file_name()?.to_string_lossy().into_owned())
}

pub(crate) fn old_pin_note(pin: &str) -> Option<String> {
    let preset = PRESET_BAZEL_VERSION;
    let patched = PRESET_BAZEL_PIN;
    let trimmed = pin.trim();
    if is_older_dx_bazel_pin(trimmed) {
        return Some(format!(
            "bazel {trimmed} is older than the release this dx needs, which is {patched}"
        ));
    }
    let base = trimmed.split('-').next().unwrap_or(trimmed);
    let (pinned, target) = (Version::parse(base).ok()?, Version::parse(preset).ok()?);
    let problem = if pinned < target {
        format!("is older than {preset}, which the dx preset targets")
    } else {
        "is not the patched Bazel the dx preset needs".to_owned()
    };
    Some(format!(
        "bazel {trimmed} {problem}; set .bazelversion to {patched}"
    ))
}

fn bazel_check(root: &Path, path: Option<OsString>) -> StatusCheck {
    let launcher = on_path(&["bazel", "bazelisk", "bazel.exe", "bazelisk.exe"], path);
    let pinned = fs::read_to_string(root.join(".bazelversion"));
    match (pinned, launcher) {
        (Ok(text), _) if text.trim().is_empty() => check(
            "bazel",
            "error",
            "unavailable: .bazelversion is empty".to_owned(),
            "dx init",
        ),
        (Ok(text), _) if old_pin_note(&text).is_some() => check(
            "bazel",
            "warn",
            old_pin_note(&text).unwrap_or_default(),
            &if is_older_dx_bazel_pin(&text) {
                "dx init".to_owned()
            } else {
                format!("write {PRESET_BAZEL_PIN} to .bazelversion")
            },
        ),
        (Ok(text), Some(found)) => check(
            "bazel",
            "ok",
            format!(
                "available: bazel {} pinned in .bazelversion, {found} on PATH",
                text.trim()
            ),
            "bazel version",
        ),
        (Ok(text), None) => check(
            "bazel",
            "warn",
            format!(
                "unknown: bazel {} pinned in .bazelversion, no bazel or bazelisk on PATH; install Bazelisk",
                text.trim()
            ),
            "install Bazelisk",
        ),
        (Err(_), Some(found)) => check(
            "bazel",
            "warn",
            format!("unknown: no .bazelversion, {found} on PATH"),
            "dx init",
        ),
        (Err(_), None) => check(
            "bazel",
            "warn",
            "unknown: no .bazelversion and no bazel or bazelisk on PATH; install Bazelisk"
                .to_owned(),
            "install Bazelisk, then dx init",
        ),
    }
}

fn shim_check(through_shim: bool) -> StatusCheck {
    if through_shim {
        return check(
            "shim",
            "ok",
            "dx runs through the dx shim".to_owned(),
            "dx shim where",
        );
    }
    check(
        "shim",
        "warn",
        "DX_SHIM is unset: this dx runs directly, not through the dx shim".to_owned(),
        "put the dx shim on PATH as dx",
    )
}

fn module_check(root: &Path) -> StatusCheck {
    if !root.join("MODULE.bazel").is_file() {
        return check(
            "module",
            "error",
            "unavailable: no MODULE.bazel in the workspace".to_owned(),
            "dx init",
        );
    }
    let dependency = match read_module_dependency(root) {
        Ok(dependency) => dependency,
        Err(error @ AdoptError::LoadModuleFile { .. }) => {
            return check(
                "module",
                "error",
                format!("unavailable: {error}"),
                "bazel mod graph",
            );
        }
        Err(error) => {
            return check(
                "module",
                "error",
                format!("unavailable: cannot {error}"),
                "dx init",
            );
        }
    };
    if let Some((name, version)) = dependency.workspace_module.as_ref()
        && name == "rules_dx"
    {
        return check(
            "module",
            "ok",
            format!(
                "not applicable: this workspace is rules_dx {}",
                version.as_deref().unwrap_or("unknown")
            ),
            "dx status",
        );
    }
    match dependency.resolved_version() {
        Some(version) if version == MODULE_VERSION => check(
            "module",
            "ok",
            format!("available: rules_dx {version} matches dx {MODULE_VERSION}"),
            "dx status",
        ),
        Some(version) => check(
            "module",
            "error",
            format!(
                "unavailable: MODULE.bazel declares rules_dx {version:?}, dx is {MODULE_VERSION}"
            ),
            &version_move_hint(version, MODULE_VERSION),
        ),
        None if dependency.override_kind.is_some() => check(
            "module",
            "warn",
            "unknown: rules_dx version comes from an override in MODULE.bazel".to_owned(),
            "dx status",
        ),
        None => check(
            "module",
            "error",
            "unavailable: MODULE.bazel and its includes have no rules_dx dependency".to_owned(),
            "dx init",
        ),
    }
}

fn load_modules(root: &Path) -> Result<Vec<ModuleFile>, String> {
    let text = fs::read_to_string(root.join("MODULE.bazel")).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            "no MODULE.bazel in the workspace".to_owned()
        } else {
            format!("cannot read MODULE.bazel: {error}")
        }
    })?;
    let read_include = |label: &str| -> Result<String, String> {
        let rel = include_rel("", label)?;
        fs::read_to_string(root.join(rel))
            .map_err(|err| format!("cannot read included {label}: {err}"))
    };
    load_with_includes(&text, &read_include).map_err(|error| match error {
        LoadError::Read(detail) => detail,
        LoadError::Parse(_) => "MODULE.bazel does not parse".to_owned(),
    })
}

fn rust_toolchain_versions(module: &ModuleFile) -> (bool, Vec<&str>) {
    let binding =
        module
            .calls_named("use_extension")
            .find_map(|call| match call.positional.as_slice() {
                &[Value::Str(ref label), Value::Str(ref name), ..]
                    if label.value == "@rules_rs//rs/toolchains:module_extension.bzl"
                        && name.value == "toolchains" =>
                {
                    call.binding.clone()
                }
                _ => None,
            });
    let tag = binding.map(|bound| format!("{bound}.toolchain"));
    let versions = module
        .calls()
        .iter()
        .filter(|call| tag.as_deref() == Some(call.name.as_str()))
        .filter_map(|call| call.str("version"))
        .collect();
    (tag.is_some(), versions)
}

fn toolchain_check(root: &Path) -> StatusCheck {
    let hint = "bazel build //...";
    let modules = match load_modules(root) {
        Ok(modules) => modules,
        Err(detail) => return check("toolchain", "warn", format!("unknown: {detail}"), hint),
    };
    let mut uses_extension = false;
    let mut versions: Vec<&str> = Vec::new();
    for module in &modules {
        let (bound, declared) = rust_toolchain_versions(module);
        uses_extension |= bound;
        versions.extend(declared);
    }
    if !uses_extension {
        return check(
            "toolchain",
            "ok",
            "not applicable: MODULE.bazel declares no rust toolchain of its own".to_owned(),
            hint,
        );
    }
    if versions.is_empty() {
        return check(
            "toolchain",
            "warn",
            "unknown: MODULE.bazel declares no rust toolchain versions".to_owned(),
            hint,
        );
    }
    let dep_version = modules
        .iter()
        .find_map(|module| module.bazel_dep_version("rules_rs").ok());
    let overridden = modules.iter().flat_map(ModuleFile::calls).any(|call| {
        call.name.ends_with("_override") && call.str("module_name") == Some("rules_rs")
    });
    let rules_rs = match dep_version {
        Some(version) if !overridden => version.value.clone(),
        _ => return check(
            "toolchain",
            "warn",
            "unknown: rules_rs version comes from an override or is not declared in MODULE.bazel"
                .to_owned(),
            hint,
        ),
    };
    let declared = versions.join(", ");
    if declared == CONSUMER_RUST_VERSION && rules_rs == CONSUMER_RULES_RS_VERSION {
        return check(
            "toolchain",
            "ok",
            format!("available: rust {declared} via rules_rs {rules_rs} declared in MODULE.bazel"),
            hint,
        );
    }
    check(
        "toolchain",
        "warn",
        format!(
            "unknown: MODULE.bazel declares rust {declared} via rules_rs {rules_rs}, dx tests rust {CONSUMER_RUST_VERSION} via rules_rs {CONSUMER_RULES_RS_VERSION}"
        ),
        hint,
    )
}

fn language_toolchain_checks(root: &Path) -> Vec<StatusCheck> {
    let Ok(modules) = load_modules(root) else {
        return Vec::new();
    };
    let hint = "bazel build //...";
    let mut checks = Vec::new();
    for row in LANGUAGE_TOOLCHAINS {
        let mut used = false;
        let mut versions: Vec<String> = Vec::new();
        for module in &modules {
            let mut bindings = Vec::new();
            for (bzl, name) in module.extensions() {
                if name == row.extension && bzl.ends_with(row.bzl_suffix) {
                    bindings.extend(
                        module
                            .extension_bindings(bzl, name)
                            .into_iter()
                            .map(|(binding, _)| binding),
                    );
                }
            }
            used |= !bindings.is_empty();
            let Some(attribute) = row.attribute else {
                continue;
            };
            for binding in &bindings {
                let tag = format!("{binding}.{}", row.tag);
                for call in module.calls_named(&tag) {
                    if let Some(version) = call.str(attribute)
                        && !versions.iter().any(|seen| seen == version)
                    {
                        versions.push(version.to_owned());
                    }
                }
            }
        }
        if !used {
            continue;
        }
        let name = format!("toolchain.{}", row.language);
        if versions.is_empty() {
            checks.push(check(
                &name,
                "warn",
                format!(
                    "unknown: MODULE.bazel uses {} but declares no literal version",
                    row.language
                ),
                hint,
            ));
        } else {
            checks.push(check(
                &name,
                "ok",
                format!(
                    "declared: {} {} in MODULE.bazel",
                    row.language,
                    versions.join(", ")
                ),
                hint,
            ));
        }
    }
    checks
}

#[must_use]
#[inline]
pub fn platform_key(os: &str, arch: &str) -> Option<&'static str> {
    let key = format!(
        "{}_{}",
        Os::parse(os)?.as_str(),
        Arch::parse(arch)?.as_str()
    );
    HOST_PLATFORMS.into_iter().find(|name| *name == key)
}

#[must_use]
#[inline]
pub fn host_check(os: &str, arch: &str) -> StatusCheck {
    platform_key(os, arch).map_or_else(
        || {
            check(
                "host",
                "error",
                format!("unavailable: {os}_{arch} is not a v1 execution platform"),
                &format!("run dx on one of {}", HOST_PLATFORMS.join(", ")),
            )
        },
        |name| {
            let note = UNSUPPORTED_HOSTS
                .iter()
                .find(|&&(host, _)| host == name)
                .map_or_else(
                    || "native qualification is not read by status".to_owned(),
                    |&(_, reason)| format!("no language supports it yet. Reason: {reason}"),
                );
            check(
                "host",
                "ok",
                format!("available: {name} is a v1 execution platform; {note}"),
                concat!("see ", docs_url!("github-ci"), " for qualified hosts"),
            )
        },
    )
}

fn imported_rc(root: &Path) -> Result<String, AdoptError> {
    let mut text = String::new();
    let root_rc = read_listed(root, ".bazelrc")?.unwrap_or_default();
    for line in root_rc.replace("\\\r\n", "").replace("\\\n", "").lines() {
        match workspace_import(line.trim()) {
            Some(rel) => text.push_str(&read_listed(root, &rel)?.unwrap_or_default()),
            None => text.push_str(line),
        }
        text.push('\n');
    }
    Ok(text)
}

fn exec_tools_check(root: &Path) -> StatusCheck {
    let text = match imported_rc(root) {
        Ok(text) => text,
        Err(error) => {
            return check(
                "exec_tools",
                "warn",
                format!("unknown: {error}"),
                "make the file readable, then run dx status again",
            );
        }
    };
    let mut mode: Option<&str> = None;
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let Some(scope) = words.next() else {
            continue;
        };
        if !matches!(
            scope,
            "build" | "common" | "build:dx_build_dev" | "common:dx_build_dev"
        ) {
            continue;
        }
        while let Some(flag) = words.next() {
            match flag.strip_prefix("--host_compilation_mode=") {
                Some(value) => mode = Some(value),
                None if flag == "--host_compilation_mode" => mode = words.next(),
                None => {}
            }
        }
    }
    match mode {
        Some("fastbuild") => check(
            "exec_tools",
            "ok",
            "available: exec tools build at fastbuild".to_owned(),
            "build --host_compilation_mode=fastbuild",
        ),
        other => check(
            "exec_tools",
            "warn",
            format!(
                "unknown: exec tools build at {} in dx_build_dev",
                other.unwrap_or("opt")
            ),
            "add build --host_compilation_mode=fastbuild to .bazelrc",
        ),
    }
}

fn init_plan_check(root: &Path) -> StatusCheck {
    let hint = "dx init";
    let plan = preflight(root, &render_consumer_module_setup());
    if !plan.applicable {
        return check(
            "init_plan",
            "ok",
            "not applicable: no MODULE.bazel to plan against, or this is the rules_dx workspace"
                .to_owned(),
            hint,
        );
    }
    let hard: Vec<String> = plan
        .hard()
        .map(|finding| format!("{} ({}:{})", finding.subject, finding.file, finding.line))
        .collect();
    if hard.is_empty() && !plan.notes.is_empty() {
        check("init_plan", "warn", plan.notes.join("; "), hint)
    } else if hard.is_empty() {
        check(
            "init_plan",
            "ok",
            "none: no hard conflicts with the init snippet".to_owned(),
            hint,
        )
    } else {
        check(
            "init_plan",
            "warn",
            format!("{} hard conflicts: {}", hard.len(), hard.join(", ")),
            hint,
        )
    }
}

fn ide_check(root: &Path) -> Option<StatusCheck> {
    let failed = dx_ide::failed_plugins(root)?;
    let missing = dx_ide::missing_outputs(root);
    if failed.is_empty() && !missing.is_empty() {
        let list: Vec<String> = missing
            .iter()
            .map(|path| format!("missing {path}"))
            .collect();
        return Some(check("ide", "error", list.join("; "), "dx sync"));
    }
    if failed.is_empty() {
        return Some(check(
            "ide",
            "ok",
            "editor files are current".to_owned(),
            "dx sync",
        ));
    }
    let names: Vec<String> = failed
        .iter()
        .map(|entry| {
            let (name, error) = (&entry.0, &entry.1);
            format!("{name}: {error}")
        })
        .collect();
    Some(check(
        "ide",
        "error",
        format!("failed: {}", names.join("; ")),
        "dx sync",
    ))
}

#[must_use]
#[inline]
pub fn observed_status_checks(root: &Path, tools: StatusCheck) -> Vec<StatusCheck> {
    let mut checks = vec![toolchain_check(root)];
    checks.extend(language_toolchain_checks(root));
    checks.extend([
        bazel_check(root, var_os("PATH")),
        module_check(root),
        init_plan_check(root),
        host_check(OS, host_arch().map_or(ARCH, Arch::as_str)),
        exec_tools_check(root),
        tools,
        shim_check(var_os("DX_SHIM").is_some()),
    ]);
    checks.extend(ide_check(root));
    checks
}

#[cfg(test)]
mod tests {
    use std::env::join_paths;
    use std::fs;

    use super::super::{MODULE_VERSION, StatusCheck};
    use super::{init_plan_check, render_status_text, toolchain_check};
    use crate::preflight::full_consumer_setup;

    fn own_toolchain_setup() -> String {
        format!(
            "bazel_dep(name = \"rules_dx\", version = \"{}\")\nbazel_dep(name = \"rules_rs\", version = \"{}\")\n\ntoolchains = use_extension(\"@rules_rs//rs/toolchains:module_extension.bzl\", \"toolchains\")\ntoolchains.toolchain(\n    name = \"my_rust_toolchains\",\n    edition = \"{}\",\n    version = \"{}\",\n)\nuse_repo(toolchains, \"my_rust_toolchains\")\n\nregister_toolchains(\"@my_rust_toolchains//...\")\n",
            crate::DX_VERSION,
            super::CONSUMER_RULES_RS_VERSION,
            dx_versions::RUST_EDITION,
            super::CONSUMER_RUST_VERSION,
        )
    }

    fn older_dx_release() -> String {
        dx_preset::PRESET_BAZEL_PIN.replace(dx_preset::PRESET_BAZEL_VERSION, "0.0.1")
    }

    fn newer_dx_release() -> String {
        format!("{}0", dx_preset::PRESET_BAZEL_PIN)
    }

    #[test]
    fn old_pin_note_reads_bazel_versions_leniently() {
        let preset = dx_preset::PRESET_BAZEL_VERSION;
        let patched = dx_preset::PRESET_BAZEL_PIN;
        assert_eq!(super::old_pin_note(patched), None);
        assert_eq!(super::old_pin_note(&format!("{patched}\n")), None);
        let stock = super::old_pin_note(preset).unwrap_or_default();
        assert!(stock.contains(patched), "{stock}");
        let release = preset
            .split_once("rc")
            .map_or(preset, |(numbers, _)| numbers);
        let rc = format!("{release}rc0");
        let note = super::old_pin_note(&rc).unwrap_or_default();
        assert!(note.contains("older than"), "{rc}: {note}");
        assert!(super::old_pin_note("0.29").is_some());
        assert!(note.contains(patched), "{note}");
        let old_fork = super::old_pin_note(&older_dx_release()).unwrap_or_default();
        assert!(old_fork.contains(patched), "{old_fork}");
        for pin in ["latest", "8.x", "fork/8.4.0", &newer_dx_release()] {
            assert_eq!(super::old_pin_note(pin), None, "{pin}");
        }
    }

    #[test]
    fn ide_check_reads_state_json() {
        let scratch = dx_test_scratch::tempdir("dx-status-ide-");
        let root = scratch.path();
        assert!(super::ide_check(root).is_none());
        fs::create_dir_all(root.join(".dx/local/ide")).expect("dir");
        let state = |text: &str| {
            fs::write(root.join(".dx/local/ide/state.json"), text).expect("state");
        };
        state(r#"{"digest":"d","plugins":{"typescript":"ok"}}"#);
        let gone = super::ide_check(root).expect("missing");
        assert_eq!(gone.status, "error");
        assert!(
            gone.detail.contains("missing .dx/local/ide/typescript/lib"),
            "{}",
            gone.detail
        );
        fs::create_dir_all(root.join(".dx/local/ide/typescript/lib")).expect("lib");
        assert_eq!(super::ide_check(root).expect("ok").status, "ok");
        state(r#"{"digest":"d","plugins":{"typescript":"boom"}}"#);
        let bad = super::ide_check(root).expect("error");
        assert_eq!(bad.status, "error");
        assert!(bad.detail.contains("typescript: boom"), "{}", bad.detail);
        assert_eq!(bad.hint, "dx sync");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn status_renders_text() {
        let scratch = dx_test_scratch::tempdir("dx-status-render-");
        let dir = scratch.path();
        fs::write(dir.join("MODULE.bazel"), own_toolchain_setup()).expect("module");
        let checks = [
            toolchain_check(dir),
            super::check("module", "warn", "a (b)".to_owned(), "dx init"),
        ];
        let toolchain = &checks[0];
        assert_eq!(toolchain.status, "ok", "{}", toolchain.detail);
        assert_eq!(
            render_status_text(&checks),
            format!(
                "toolchain: ok ({}) hint: {}\nmodule: warn (a (b)) hint: dx init",
                toolchain.detail, toolchain.hint
            )
        );
    }

    #[test]
    fn language_toolchains_are_reported_per_family() {
        let scratch = dx_test_scratch::tempdir("dx-status-languages-");
        let dir = scratch.path();
        fs::write(
            dir.join("MODULE.bazel"),
            r#"
python = use_extension("@rules_python//python/extensions:python.bzl", "python")
python.toolchain(python_version = "3.12")
go_sdk = use_extension("@rules_go//go:extensions.bzl", "go_sdk")
go_sdk.download(version = "1.24.1")
node = use_extension("@rules_nodejs//nodejs:extensions.bzl", "node")
node.toolchain(node_version = pinned)
"#,
        )
        .expect("module");
        let checks = super::language_toolchain_checks(dir);
        let line = |name: &str| {
            checks
                .iter()
                .find(|item| item.name == name)
                .map(|item| (item.status.as_str(), item.detail.as_str()))
        };
        assert_eq!(
            line("toolchain.python"),
            Some(("ok", "declared: python 3.12 in MODULE.bazel"))
        );
        assert_eq!(
            line("toolchain.go"),
            Some(("ok", "declared: go 1.24.1 in MODULE.bazel"))
        );
        let node = line("toolchain.node").expect("node");
        assert_eq!(node.0, "warn");
        assert!(node.1.starts_with("unknown:"), "{}", node.1);
        assert!(line("toolchain.swift").is_none());
    }

    #[test]
    fn toolchain_check_reports_an_unreadable_module() {
        let scratch = dx_test_scratch::tempdir("dx-status-unreadable-");
        let dir = scratch.path();
        fs::create_dir_all(dir.join("MODULE.bazel")).expect("module dir");
        let check = toolchain_check(dir);
        assert_eq!(check.status, "warn");
        assert!(
            check
                .detail
                .starts_with("unknown: cannot read MODULE.bazel:"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn toolchain_check_reads_the_workspace_module() {
        let scratch = dx_test_scratch::tempdir("dx-status-toolchain-");
        let dir = scratch.path();
        let run = |module: &str| {
            fs::write(dir.join("MODULE.bazel"), module).expect("module");
            toolchain_check(dir)
        };
        let missing = toolchain_check(dir);
        assert_eq!(missing.status, "warn");
        assert_eq!(missing.detail, "unknown: no MODULE.bazel in the workspace");
        let broken = run("bazel_dep(");
        assert_eq!(broken.status, "warn");
        assert_eq!(broken.detail, "unknown: MODULE.bazel does not parse");
        let java = run("bazel_dep(name = \"rules_java\", version = \"8.0.0\")\n");
        assert_eq!(java.status, "ok", "{}", java.detail);
        assert_eq!(
            java.detail,
            "not applicable: MODULE.bazel declares no rust toolchain of its own"
        );
        let legacy = run(&full_consumer_setup());
        assert_eq!(legacy.status, "ok", "{}", legacy.detail);
        assert!(
            legacy.detail.starts_with("not applicable:"),
            "{}",
            legacy.detail
        );
        let setup = own_toolchain_setup();
        let none = run(&setup.replace(
            &format!("    version = \"{}\",\n", super::CONSUMER_RUST_VERSION),
            "",
        ));
        assert_eq!(none.status, "warn");
        assert!(none.detail.starts_with("unknown:"), "{}", none.detail);
        let ok = run(&setup);
        assert_eq!(ok.status, "ok", "{}", ok.detail);
        assert_eq!(
            ok.detail,
            format!(
                "available: rust {} via rules_rs {} declared in MODULE.bazel",
                super::CONSUMER_RUST_VERSION,
                super::CONSUMER_RULES_RS_VERSION
            )
        );
        let renamed = run(&setup
            .replace("toolchains = use_extension", "rs = use_extension")
            .replace("toolchains.toolchain", "rs.toolchain")
            .replace("use_repo(toolchains,", "use_repo(rs,"));
        assert_eq!(renamed.status, "ok", "{}", renamed.detail);
        let skew = run(&setup.replace(super::CONSUMER_RUST_VERSION, "9.9.9"));
        assert_eq!(skew.status, "warn");
        assert!(skew.detail.contains("9.9.9"), "{}", skew.detail);
        assert!(
            skew.detail.contains(super::CONSUMER_RUST_VERSION),
            "{}",
            skew.detail
        );
        let overridden = run(&format!(
            "{setup}single_version_override(module_name = \"rules_rs\", version = \"0.2.6\")\n"
        ));
        assert_eq!(overridden.status, "warn");
        assert!(
            overridden.detail.contains("override"),
            "{}",
            overridden.detail
        );
        let no_dep = run(&setup.replace(
            &format!(
                "bazel_dep(name = \"rules_rs\", version = \"{}\")\n",
                super::CONSUMER_RULES_RS_VERSION
            ),
            "",
        ));
        assert_eq!(no_dep.status, "warn");
    }

    #[test]
    fn toolchain_checks_follow_includes() {
        let scratch = dx_test_scratch::tempdir("dx-status-includes-");
        let dir = scratch.path();
        let setup = own_toolchain_setup();
        let (head, rest) = setup
            .split_once("toolchains = use_extension")
            .expect("rust extension");
        let (rust_body, tail) = rest
            .split_once("\nregister_toolchains")
            .expect("register_toolchains");
        let rust_text = format!("toolchains = use_extension{rust_body}");
        fs::write(dir.join("rust.MODULE.bazel"), &rust_text).expect("rust include");
        fs::create_dir_all(dir.join("bazel")).expect("dir");
        fs::write(
            dir.join("bazel/python.MODULE.bazel"),
            "python = use_extension(\"@rules_python//python/extensions:python.bzl\", \"python\")\n\
             python.toolchain(python_version = \"3.12\")\n",
        )
        .expect("python include");
        let root = format!(
            "{head}register_toolchains{tail}include(\"//:rust.MODULE.bazel\")\ninclude(\"//bazel:python.MODULE.bazel\")\n"
        );
        fs::write(dir.join("MODULE.bazel"), &root).expect("module");
        let rust_check = toolchain_check(dir);
        assert_eq!(rust_check.status, "ok", "{}", rust_check.detail);
        let checks = super::language_toolchain_checks(dir);
        let python = checks
            .iter()
            .find(|item| item.name == "toolchain.python")
            .map(|item| (item.status.as_str(), item.detail.as_str()));
        assert_eq!(
            python,
            Some(("ok", "declared: python 3.12 in MODULE.bazel"))
        );
        fs::remove_file(dir.join("rust.MODULE.bazel")).expect("remove include");
        let unread = toolchain_check(dir);
        assert_eq!(unread.status, "warn");
        assert!(
            unread
                .detail
                .contains("cannot read included //:rust.MODULE.bazel"),
            "{}",
            unread.detail
        );
        assert_eq!(
            super::language_toolchain_checks(dir),
            Vec::<StatusCheck>::new()
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn bazel_check_reads_the_pin_and_launcher() {
        let scratch = dx_test_scratch::tempdir("dx-status-bazel-");
        let dir = scratch.path().to_path_buf();
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).expect("bin");
        fs::write(bin.join("bazelisk"), "").expect("launcher");
        let path = Some(join_paths([&bin]).expect("path"));
        fs::write(dir.join(".bazelversion"), "8.0.0\n").expect("pin");
        let old = super::bazel_check(&dir, path.clone());
        assert_eq!(old.status, "warn", "{}", old.detail);
        assert!(old.detail.contains("8.0.0"), "{}", old.detail);
        assert!(
            old.hint.contains(dx_preset::PRESET_BAZEL_PIN),
            "{}",
            old.hint
        );
        fs::write(dir.join(".bazelversion"), older_dx_release()).expect("pin");
        let moved = super::bazel_check(&dir, path.clone());
        assert_eq!(
            (moved.status.as_str(), moved.hint.as_str()),
            ("warn", "dx init")
        );
        for kept in ["latest\n", &newer_dx_release()] {
            fs::write(dir.join(".bazelversion"), kept).expect("pin");
            let ok = super::bazel_check(&dir, path.clone());
            assert_eq!(ok.status, "ok", "{}", ok.detail);
            assert!(ok.detail.starts_with("available:"), "{}", ok.detail);
        }
        fs::write(dir.join(".bazelversion"), "\n").expect("empty pin");
        let empty = super::bazel_check(&dir, path);
        assert_eq!(empty.status, "error");
        fs::remove_file(dir.join(".bazelversion")).expect("rm pin");
        let unknown = super::bazel_check(&dir, None);
        assert_eq!(unknown.status, "warn");
        assert!(unknown.detail.starts_with("unknown:"), "{}", unknown.detail);
    }

    #[test]
    fn shim_check_warns_when_dx_runs_directly() {
        let direct = super::shim_check(false);
        assert_eq!(direct.status, "warn");
        assert_eq!(
            direct.detail,
            "DX_SHIM is unset: this dx runs directly, not through the dx shim"
        );
        assert_eq!(direct.hint, "put the dx shim on PATH as dx");
        assert_eq!(super::shim_check(true).status, "ok");
    }

    #[test]
    fn module_check_quotes_an_empty_or_invalid_version_and_hints_the_rewrite() {
        let scratch = dx_test_scratch::tempdir("dx-status-modhint-");
        for version in ["", "v1"] {
            fs::write(
                scratch.path().join("MODULE.bazel"),
                format!("bazel_dep(name = \"rules_dx\", version = \"{version}\")\n"),
            )
            .expect("module");
            let check = super::module_check(scratch.path());
            assert_eq!(check.status, "error");
            assert_eq!(
                check.detail,
                format!(
                    "unavailable: MODULE.bazel declares rules_dx {version:?}, dx is {MODULE_VERSION}"
                )
            );
            assert_eq!(check.hint, format!("dx upgrade --to {MODULE_VERSION}"));
        }
    }

    #[test]
    fn module_check_detects_missing_and_mismatched_module() {
        let scratch = dx_test_scratch::tempdir("dx-status-module-");
        let dir = scratch.path().to_path_buf();
        fs::create_dir_all(&dir).expect("dir");
        let missing = super::module_check(&dir);
        assert_eq!(missing.status, "error");
        assert_eq!(missing.hint, "dx init");
        fs::write(
            dir.join("MODULE.bazel"),
            "bazel_dep(name = \"rules_dx\", version = \"9.9.9\")\n",
        )
        .expect("module");
        let skew = super::module_check(&dir);
        assert_eq!(skew.status, "error");
        assert!(skew.detail.contains("9.9.9"), "{}", skew.detail);
        fs::write(
            dir.join("MODULE.bazel"),
            format!("bazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"),
        )
        .expect("module");
        assert_eq!(super::module_check(&dir).status, "ok");
        fs::write(
            dir.join("MODULE.bazel"),
            "single_version_override(module_name = \"rules_dx\", version = \"9.9.9\")\n",
        )
        .expect("module");
        let overridden = super::module_check(&dir);
        assert_eq!(overridden.status, "error");
        assert!(overridden.detail.contains("9.9.9"), "{}", overridden.detail);
        fs::write(
            dir.join("MODULE.bazel"),
            format!("single_version_override(module_name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"),
        )
        .expect("module");
        assert_eq!(super::module_check(&dir).status, "ok");
        fs::write(
            dir.join("MODULE.bazel"),
            "git_override(module_name = \"rules_dx\", remote = \"r\", commit = \"c\")\n",
        )
        .expect("module");
        let git = super::module_check(&dir);
        assert_eq!(git.status, "warn");
        assert!(git.detail.starts_with("unknown:"), "{}", git.detail);
        fs::write(dir.join("MODULE.bazel"), "module(name = \"app\")\n").expect("module");
        assert_eq!(super::module_check(&dir).status, "error");
    }

    #[test]
    fn module_check_reads_an_included_declaration() {
        let scratch = dx_test_scratch::tempdir("dx-status-module-include-");
        let dir = scratch.path().to_path_buf();
        fs::write(
            dir.join("MODULE.bazel"),
            "include(\"//:dx.MODULE.bazel\")\n",
        )
        .expect("module");
        fs::write(
            dir.join("dx.MODULE.bazel"),
            format!("bazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"),
        )
        .expect("include");
        let found = super::module_check(&dir);
        assert_eq!(found.status, "ok", "{}", found.detail);
    }

    #[test]
    fn module_check_reports_a_broken_module_file() {
        let scratch = dx_test_scratch::tempdir("dx-status-module-broken-");
        let dir = scratch.path().to_path_buf();
        fs::write(dir.join("MODULE.bazel"), "bazel_dep(name = \"rules_dx\"\n").expect("module");
        let broken = super::module_check(&dir);
        assert_eq!(broken.status, "error");
        assert_ne!(broken.hint, "dx init");
        assert!(
            broken.detail.contains("MODULE.bazel or its includes"),
            "{}",
            broken.detail
        );
    }

    #[test]
    fn module_check_reports_a_missing_include() {
        let scratch = dx_test_scratch::tempdir("dx-status-module-missing-include-");
        let dir = scratch.path().to_path_buf();
        fs::write(
            dir.join("MODULE.bazel"),
            "include(\"//:gone.MODULE.bazel\")\n",
        )
        .expect("module");
        let missing = super::module_check(&dir);
        assert_eq!(missing.status, "error");
        assert!(
            missing.detail.contains("cannot read included"),
            "{}",
            missing.detail
        );
    }

    #[test]
    fn observed_checks_take_the_observed_tools_check() {
        let scratch = dx_test_scratch::tempdir("dx-status-observed-");
        let dir = scratch.path().to_path_buf();
        fs::create_dir_all(&dir).expect("dir");
        let tools = StatusCheck {
            name: "tools".to_owned(),
            status: "error".to_owned(),
            detail: "unavailable: observed".to_owned(),
            hint: "dx sync".to_owned(),
        };
        let checks = super::observed_status_checks(&dir, tools.clone());
        let names: Vec<&str> = checks.iter().map(|check| check.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "toolchain",
                "bazel",
                "module",
                "init_plan",
                "host",
                "exec_tools",
                "tools",
                "shim"
            ]
        );
        assert_eq!(checks[6], tools);
    }

    #[test]
    fn exec_tools_check_reads_the_host_compilation_mode() {
        let scratch = dx_test_scratch::tempdir("dx-status-exec-");
        let dir = scratch.path().to_path_buf();
        fs::create_dir_all(&dir).expect("dir");
        let missing = super::exec_tools_check(&dir);
        assert_eq!(missing.status, "warn");
        assert!(missing.hint.contains("--host_compilation_mode=fastbuild"));
        fs::write(dir.join(".bazelrc"), "build --host_compilation_mode=opt\n").expect("rc");
        assert_eq!(super::exec_tools_check(&dir).status, "warn");
        fs::write(
            dir.join(".bazelrc"),
            "build:dx_build_dev --host_compilation_mode=fastbuild\n",
        )
        .expect("rc");
        assert_eq!(super::exec_tools_check(&dir).status, "ok");
        let preset = dx_preset::PRESET_FILE;
        fs::create_dir_all(dir.join(".dx")).expect("preset dir");
        fs::write(dir.join(preset), dx_preset::render(dx_preset::DEFAULT_REPO)).expect("preset");
        let import = dx_preset::import_line();
        fs::write(dir.join(".bazelrc"), format!("{import}\n")).expect("rc");
        assert_eq!(super::exec_tools_check(&dir).status, "ok", "{preset}");
        fs::write(
            dir.join(".bazelrc"),
            format!("{import}\nbuild --host_compilation_mode=opt\n"),
        )
        .expect("rc");
        assert_eq!(
            super::exec_tools_check(&dir).status,
            "warn",
            "a root line after the import wins: {preset}"
        );
        fs::write(dir.join(".bazelrc"), format!("# {import}\n")).expect("rc");
        assert_eq!(super::exec_tools_check(&dir).status, "warn", "{preset}");
    }

    #[test]
    fn exec_tools_check_reads_rc_files_that_are_not_utf8() {
        let scratch = dx_test_scratch::tempdir("dx-status-exec-latin1-");
        let dir = scratch.path();
        let rc = b"# caf\xe9\nbuild --host_compilation_mode=fastbuild\n";
        fs::write(dir.join(".bazelrc"), rc).expect("rc");
        assert_eq!(super::exec_tools_check(dir).status, "ok");
        fs::write(dir.join(".bazelrc"), "import %workspace%/more.bazelrc\n").expect("rc");
        fs::write(dir.join("more.bazelrc"), rc).expect("imported");
        assert_eq!(super::exec_tools_check(dir).status, "ok", "imported");
    }

    #[cfg(unix)]
    #[test]
    fn exec_tools_check_names_an_rc_file_it_cannot_read() {
        let scratch = dx_test_scratch::tempdir("dx-status-exec-unreadable-");
        let dir = scratch.path();
        let imported = dir.join("more.bazelrc");
        std::os::unix::fs::symlink(&imported, &imported).expect("symlink loop");
        fs::write(dir.join(".bazelrc"), "import %workspace%/more.bazelrc\n").expect("rc");
        let found = super::exec_tools_check(dir);
        assert_eq!(found.status, "warn");
        assert!(
            found.detail.contains("read more.bazelrc"),
            "{}",
            found.detail
        );
        assert!(!found.detail.contains("opt"), "{}", found.detail);
    }

    #[test]
    fn exec_tools_check_reads_every_flag_on_a_line() {
        let scratch = dx_test_scratch::tempdir("dx-status-exec-flags-");
        let dir = scratch.path().to_path_buf();
        for rc in [
            "build --config=ci --host_compilation_mode=fastbuild\n",
            "build --host_compilation_mode fastbuild\n",
        ] {
            fs::write(dir.join(".bazelrc"), rc).expect("rc");
            assert_eq!(super::exec_tools_check(&dir).status, "ok", "{rc:?}");
        }
        fs::write(
            dir.join(".bazelrc"),
            "build --host_compilation_mode=fastbuild --host_compilation_mode=opt\n",
        )
        .expect("rc");
        assert_eq!(super::exec_tools_check(&dir).status, "warn");
    }

    #[test]
    fn host_check_rejects_unsupported_hosts() {
        assert_eq!(super::host_check("linux", "x86_64").status, "ok");
        assert_eq!(super::host_check("windows", "aarch64").status, "ok");
        let bad = super::host_check("freebsd", "riscv64");
        assert_eq!(bad.status, "error");
        assert!(bad.detail.starts_with("unavailable:"), "{}", bad.detail);
    }

    #[test]
    fn host_check_says_why_no_language_supports_the_host() {
        for (host, reason) in super::UNSUPPORTED_HOSTS {
            let (os, arch) = host.split_once('_').expect("host key");
            let shown = super::host_check(os, arch);
            assert_eq!(shown.status, "ok");
            assert!(shown.detail.ends_with(reason), "{}", shown.detail);
        }
        assert!(
            !super::host_check("linux", "x86_64")
                .detail
                .contains("no language")
        );
    }

    #[test]
    fn init_plan_check_reports_hard_conflicts_only() {
        let scratch = dx_test_scratch::tempdir("dx-status-init-plan-");
        let dir = scratch.path();
        let run = |module: Option<&str>| {
            let path = dir.join("MODULE.bazel");
            match module {
                Some(text) => fs::write(&path, text).expect("module"),
                None => {
                    dx_atomic_fs::discard_file(&path);
                }
            }
            init_plan_check(dir)
        };
        let none = run(None);
        assert!(none.status == "ok" && none.detail.starts_with("not applicable"));
        let adopted = run(Some(&format!(
            "module(name = \"app\")\n{}",
            full_consumer_setup()
        )));
        assert!(
            adopted.status == "ok" && adopted.detail.starts_with("none"),
            "{adopted:?}"
        );
        fs::write(dir.join("MODULE.bazel"), b"# caf\xe9\n").expect("module");
        let unread = init_plan_check(dir);
        assert!(
            unread.status == "warn" && unread.detail.starts_with("MODULE.bazel not compared"),
            "{unread:?}"
        );
    }
}
