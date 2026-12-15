#[cfg(test)]
mod tests {
    use super::*;

    fn manifest_of(ecosystem: Ecosystem) -> &'static str {
        ecosystem.manifest_name()
    }

    fn module() -> String {
        format!(
            r#"
module(name = "demo")
crate = use_extension("@rules_rs//rs:extensions.bzl", "crate")
crate.from_cargo(
    cargo_lock = "//:{}",
    cargo_toml = "//:{}",
)
crate.from_cargo(
    name = "tools",
    cargo_lock = "//tools/rust:{}",
)
go = use_extension("@gazelle//:extensions.bzl", "go_deps")
go.from_cargo(name = "nope", cargo_lock = "//:other.lock")
"#,
            Ecosystem::Cargo.lockfile(),
            manifest_of(Ecosystem::Cargo),
            Ecosystem::Cargo.lockfile()
        )
    }

    #[test]
    fn gem_hubs_classify_ruby_locks() {
        let ruby = dx_families::hub("ruby").expect("ruby hub");
        let module = format!(
            "ruby = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nruby.lock(name = \"gems\", lock = \"//third_party/ruby:{}\")\n",
            ruby.lock.as_deref().expect("ruby lock")
        );
        let hubs = module_hubs(&module).expect("hubs");
        assert_eq!(
            classify(
                &format!(
                    "third_party/ruby/{}",
                    ruby.state.as_deref().expect("ruby state")
                ),
                &hubs
            ),
            LockKind::Ruby(vec!["gems".to_owned()])
        );
        assert_eq!(
            classify(Ecosystem::Cargo.lockfile(), &hubs),
            LockKind::Unknown
        );
    }

    #[test]
    fn crate_hubs_read_literal_from_cargo_calls() {
        let hubs = module_hubs(&module()).expect("hubs");
        assert_eq!(
            hubs,
            [
                Hub {
                    name: "crates".to_owned(),
                    lock_path: Ecosystem::Cargo.lockfile().to_owned(),
                    lockfile: None,
                    pip: false,
                    maven: false,
                    go: false,
                    gems: false,
                    pnpm_lockfile: None,
                },
                Hub {
                    name: "tools".to_owned(),
                    lock_path: format!("tools/rust/{}", Ecosystem::Cargo.lockfile()),
                    lockfile: None,
                    pip: false,
                    maven: false,
                    go: false,
                    gems: false,
                    pnpm_lockfile: None,
                },
            ]
        );
        assert_eq!(module_hubs("module(name = \"x\")\n"), Ok(Vec::new()));
        let computed = &format!(
            "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = NAME, cargo_lock = \"//:{}\")\n",
            Ecosystem::Cargo.lockfile()
        );
        let _unused = module_hubs(computed).unwrap_err();
        let other_repo = &format!(
            "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(cargo_lock = \"@other//:{}\")\n",
            Ecosystem::Cargo.lockfile()
        );
        drop(module_hubs(other_repo).unwrap_err());
        drop(module_hubs("crate.from_cargo(\n").unwrap_err());
    }

    #[test]
    fn go_hub_extension_files_classify() {
        let module = &format!(
            "go = use_extension(\"@rules_dx//go:extensions.bzl\", \"go\")\ngo.from_file(go_mod = \"//third_party/go:{}\")\n",
            manifest_of(Ecosystem::Go)
        );
        let hubs = module_hubs(module).expect("hubs");
        let kind = LockKind::Go(vec!["go".to_owned()]);
        assert_eq!(
            classify(
                &format!("third_party/go/{}", manifest_of(Ecosystem::Go)),
                &hubs
            ),
            kind
        );
        assert_eq!(
            classify(
                &format!("third_party/go/{}", Ecosystem::Go.lockfile()),
                &hubs
            ),
            kind
        );
    }

    #[test]
    fn go_deps_files_classify() {
        let module = &format!(
            "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//third_party/go:{}\")\n",
            manifest_of(Ecosystem::Go)
        );
        let hubs = module_hubs(module).expect("hubs");
        let kind = LockKind::Go(vec!["go_deps".to_owned()]);
        assert_eq!(
            classify(
                &format!("third_party/go/{}", manifest_of(Ecosystem::Go)),
                &hubs
            ),
            kind
        );
        assert_eq!(
            classify(
                &format!("third_party/go/{}", Ecosystem::Go.lockfile()),
                &hubs
            ),
            kind
        );
        assert_eq!(classify(Ecosystem::Go.lockfile(), &hubs), LockKind::Unknown);
    }

    #[test]
    fn classify_names_the_hubs_of_each_lock() {
        let hubs = module_hubs(&module()).expect("hubs");
        assert_eq!(
            classify(Ecosystem::Cargo.lockfile(), &hubs),
            LockKind::Cargo(vec!["crates".to_owned()])
        );
        assert_eq!(
            classify(
                &format!("tools/rust/{}", Ecosystem::Cargo.lockfile()),
                &hubs
            ),
            LockKind::Cargo(vec!["tools".to_owned()])
        );
        assert_eq!(classify("other.lock", &hubs), LockKind::Unknown);
    }

    #[test]
    fn one_module_names_its_pip_maven_and_cargo_hubs() {
        let module = format!(
            "{}{}{}",
            "pip = use_extension(\"@rules_python//python/extensions:pip.bzl\", \"pip\")\npip.parse(hub_name = \"pypi\", requirements_lock = \"//py:requirements_lock.txt\")\n",
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = \"jvm\", lock_file = \"//java:maven_install.json\")\n",
            module()
        );
        let hubs = module_hubs(&module).expect("hubs");
        assert_eq!(
            classify("py/requirements_lock.txt", &hubs),
            LockKind::Pip(vec!["pypi".to_owned()])
        );
        assert_eq!(
            classify("java/maven_install.json", &hubs),
            LockKind::Maven(vec!["jvm".to_owned()])
        );
        assert_eq!(
            classify(
                &format!("tools/rust/{}", Ecosystem::Cargo.lockfile()),
                &hubs
            ),
            LockKind::Cargo(vec!["tools".to_owned()])
        );
    }

    fn npm_module() -> String {
        format!(
            r#"
npm = use_extension("@aspect_rules_js//npm:extensions.bzl", "npm")
npm.npm_translate_lock(name = "npm", pnpm_lock = "//web:{}")
"#,
            Ecosystem::Npm.lockfile()
        )
    }

    #[test]
    fn rules_dx_hub_extensions_are_read_like_the_upstream_ones() {
        let upstream = format!("{}{}", module(), npm_module());
        let dx = upstream
            .replace(
                "use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")",
                "use_extension(\"@rules_dx//rust:extensions.bzl\", \"cargo\")",
            )
            .replace(
                "@aspect_rules_js//npm:extensions.bzl",
                "@rules_dx//javascript:extensions.bzl",
            );
        assert_ne!(dx, upstream);
        assert!(!dx.contains("@rules_rs//") && !dx.contains("@aspect_rules_js//"));
        let hubs = module_hubs(&dx).expect("hubs");
        assert_ne!(hubs.len(), 0);
        assert_eq!(hubs, module_hubs(&upstream).expect("hubs"));
        assert!(is_crate_extension("//rust:extensions.bzl", "cargo"));
        assert!(!is_crate_extension(
            "@rules_rust//rust:extensions.bzl",
            "rust"
        ));
    }

    #[test]
    fn npm_translate_lock_hubs_classify_pnpm_locks() {
        let hubs = module_hubs(&npm_module()).expect("hubs");
        assert_eq!(
            classify(&format!("web/{}", Ecosystem::Npm.lockfile()), &hubs),
            LockKind::Pnpm(vec!["npm".to_owned()])
        );
        assert_eq!(
            classify(Ecosystem::Npm.lockfile(), &hubs),
            LockKind::Unknown
        );
        drop(
            module_hubs(
                &npm_module().replace(&format!("\"//web:{}\"", Ecosystem::Npm.lockfile()), "LOCK"),
            )
            .unwrap_err(),
        );
    }
}
extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};

use dx_adopt::dependency_sets::Ecosystem;
use dx_module_bazel::{Call, ModuleFile};
use dx_path::label::{Label, Repo};

use dx_adopt::dependency_sets;

const CRATE_EXTENSION_BZL: &str = "//rs:extensions.bzl";
const NPM_EXTENSION_BZL: &str = "npm:extensions.bzl";
const CARGO_HUB_BZL: &str = "//rust:extensions.bzl";
const NPM_HUB_BZL: &str = "//javascript:extensions.bzl";

const PIP_EXTENSION_BZL: &str = "python/extensions:pip.bzl";
const PIP_REQUIREMENT_ARGS: &[&str] = &[
    "requirements_lock",
    "requirements_linux",
    "requirements_darwin",
    "requirements_windows",
];

const MAVEN_EXTENSION: &str = "extensions.bzl";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Hub {
    pub lock_path: String,
    pub gems: bool,
    pub go: bool,
    pub lockfile: Option<String>,
    pub maven: bool,
    pub name: String,
    pub pip: bool,
    pub pnpm_lockfile: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum LockKind {
    Cargo(Vec<String>),
    Go(Vec<String>),
    Maven(Vec<String>),
    Pip(Vec<String>),
    Pnpm(Vec<String>),
    Ruby(Vec<String>),
    Unknown,
}

pub(crate) fn is_crate_extension(bzl: &str, name: &str) -> bool {
    (bzl.ends_with(CRATE_EXTENSION_BZL) && name == "crate")
        || (bzl.ends_with(CARGO_HUB_BZL) && name == "cargo")
}

fn is_npm_extension(bzl: &str, name: &str) -> bool {
    name == "npm" && (bzl.ends_with(NPM_EXTENSION_BZL) || bzl.ends_with(NPM_HUB_BZL))
}

fn literal(
    call: &Call,
    key: &str,
    index: Option<usize>,
) -> Result<Option<String>, dx_error::DxError> {
    let value = index
        .and_then(|position| call.positional.get(position))
        .or_else(|| call.arg(key));
    value.map_or(Ok(None), |other| {
        other
            .as_str_literal()
            .map(|literal| Some(literal.value.clone()))
            .ok_or_else(|| {
                dx_error::DxError::failure(format!(
                    "{} at MODULE.bazel line {} has a computed {key}",
                    call.name, call.line
                ))
            })
    })
}

fn workspace_path(label: &str) -> Result<String, dx_error::DxError> {
    let parsed = Label::parse(label).filter(|parsed| {
        matches!(
            parsed.repo,
            Repo::Local | Repo::Apparent("") | Repo::Canonical("")
        )
    });
    let Some(label_parsed) = parsed else {
        return Err(dx_error::DxError::failure(format!(
            "label {label} is not in the main repository"
        )));
    };
    if !label_parsed.relative && !label.contains(':') {
        return Err(dx_error::DxError::failure(format!(
            "label {label} names no file"
        )));
    }
    Ok(label_parsed.file_path())
}

pub(crate) fn module_hubs(module_text: &str) -> Result<Vec<Hub>, dx_error::DxError> {
    let module = ModuleFile::parse(module_text)
        .map_err(|error| dx_error::DxError::failure(error.to_string()))?;
    let mut hubs = crate_hubs(&module)?;
    hubs.extend(pip_hubs(&module));
    hubs.extend(maven_hubs(&module));
    hubs.extend(gem_hubs(&module)?);
    Ok(hubs)
}

fn crate_hubs(module: &ModuleFile) -> Result<Vec<Hub>, dx_error::DxError> {
    let mut bindings: BTreeSet<&str> = BTreeSet::new();
    let mut npm_bindings: BTreeSet<&str> = BTreeSet::new();
    for call in module.calls_named("use_extension") {
        if call.unpacked {
            return Err(dx_error::DxError::failure(format!(
                "use_extension at MODULE.bazel line {} unpacks its arguments",
                call.line
            )));
        }
        let bzl = literal(call, "extension_bzl_file", Some(0))?.unwrap_or_default();
        let name = literal(call, "extension_name", Some(1))?.unwrap_or_default();
        if is_crate_extension(&bzl, &name)
            && let Some(ref binding) = call.binding
        {
            let _inserted = bindings.insert(binding);
        }
        if is_npm_extension(&bzl, &name)
            && let Some(ref binding) = call.binding
        {
            let _inserted = npm_bindings.insert(binding);
        }
    }
    let mut hubs = Vec::new();
    for call in module.calls() {
        if let Some((binding, "npm_translate_lock")) = call.name.split_once('.') {
            if npm_bindings.contains(binding) {
                if call.unpacked {
                    return Err(dx_error::DxError::failure(format!(
                        "{} at MODULE.bazel line {} unpacks its arguments",
                        call.name, call.line
                    )));
                }
                let name = literal(call, "name", Some(0))?.ok_or_else(|| {
                    dx_error::DxError::failure({
                        format!(
                            "{} at MODULE.bazel line {} has no name",
                            call.name, call.line
                        )
                    })
                })?;
                let pnpm_lock = literal(call, "pnpm_lock", None)?.ok_or_else(|| {
                    dx_error::DxError::failure({
                        format!(
                            "{} at MODULE.bazel line {} has no pnpm_lock",
                            call.name, call.line
                        )
                    })
                })?;
                hubs.push(Hub {
                    name,
                    lock_path: String::new(),
                    lockfile: None,
                    pip: false,
                    maven: false,
                    go: false,
                    gems: false,
                    pnpm_lockfile: Some(workspace_path(&pnpm_lock)?),
                });
            }
            continue;
        }
        let Some((binding, "from_cargo")) = call.name.split_once('.') else {
            continue;
        };
        if !bindings.contains(binding) {
            continue;
        }
        if call.unpacked {
            return Err(dx_error::DxError::failure(format!(
                "{} at MODULE.bazel line {} unpacks its arguments",
                call.name, call.line
            )));
        }
        let name = match literal(call, "name", None)? {
            Some(name) => name,
            None => dx_families::hub("cargo")
                .ok_or_else(|| {
                    dx_error::DxError::failure("cargo has no setup.hubs entry".to_owned())
                })?
                .hub
                .clone(),
        };
        let cargo_lock = literal(call, "cargo_lock", None)?.ok_or_else(|| {
            dx_error::DxError::failure({
                format!(
                    "{} at MODULE.bazel line {} has no cargo_lock",
                    call.name, call.line
                )
            })
        })?;
        hubs.push(Hub {
            name,
            lock_path: workspace_path(&cargo_lock)?,
            lockfile: None,
            pip: false,
            maven: false,
            go: false,
            gems: false,
            pnpm_lockfile: None,
        });
    }
    hubs.extend(go_hubs(module));
    Ok(hubs)
}

fn go_hubs(module: &ModuleFile) -> Vec<Hub> {
    let mut bindings: BTreeMap<&str, String> = BTreeMap::new();
    for call in module.calls_named("use_extension") {
        let bzl = literal(call, "extension_bzl_file", Some(0)).ok().flatten();
        let name = literal(call, "extension_name", Some(1)).ok().flatten();
        let hub_extension = match name.as_deref() {
            Some("go_deps") => bzl.is_some_and(|file| file.ends_with("extensions.bzl")),
            Some("go") => bzl.is_some_and(|file| file.ends_with("//go:extensions.bzl")),
            _ => false,
        };
        if hub_extension && let (Some(binding), Some(extension)) = (call.binding.as_ref(), name) {
            drop(bindings.insert(binding, extension));
        }
    }
    let mut hubs = Vec::new();
    for call in module.calls() {
        let Some((binding, "from_file")) = call.name.split_once('.') else {
            continue;
        };
        let Some(extension) = bindings.get(binding).filter(|_| !call.unpacked) else {
            continue;
        };
        let Some(go_mod) = literal(call, "go_mod", None)
            .ok()
            .flatten()
            .and_then(|label| workspace_path(&label).ok())
        else {
            continue;
        };
        let manifest = Ecosystem::Go.manifest_name();
        let dir = go_mod.strip_suffix(manifest).unwrap_or("");
        if dir.len().saturating_add(manifest.len()) != go_mod.len() {
            continue;
        }
        hubs.push(Hub {
            name: extension.clone(),
            lockfile: Some(format!("{dir}{}", Ecosystem::Go.lockfile())),
            lock_path: go_mod,
            pip: false,
            maven: false,
            go: true,
            gems: false,
            pnpm_lockfile: None,
        });
    }
    hubs
}

fn pip_hubs(module: &ModuleFile) -> Vec<Hub> {
    let mut bindings: BTreeSet<&str> = BTreeSet::new();
    for call in module.calls_named("use_extension") {
        if call.unpacked {
            continue;
        }
        let bzl = literal(call, "extension_bzl_file", Some(0))
            .ok()
            .flatten()
            .unwrap_or_default();
        let name = literal(call, "extension_name", Some(1))
            .ok()
            .flatten()
            .unwrap_or_default();
        if bzl.ends_with(PIP_EXTENSION_BZL)
            && name == "pip"
            && let Some(ref binding) = call.binding
        {
            let _inserted = bindings.insert(binding);
        }
    }
    let mut hubs = Vec::new();
    for call in module.calls() {
        let Some((binding, "parse")) = call.name.split_once('.') else {
            continue;
        };
        if !bindings.contains(binding) || call.unpacked {
            continue;
        }
        let Ok(Some(name)) = literal(call, "hub_name", None) else {
            continue;
        };
        for arg in PIP_REQUIREMENT_ARGS {
            let Ok(Some(label)) = literal(call, arg, None) else {
                continue;
            };
            if let Ok(path) = workspace_path(&label) {
                hubs.push(Hub {
                    name: name.clone(),
                    lock_path: path,
                    lockfile: None,
                    pip: true,
                    maven: false,
                    go: false,
                    gems: false,
                    pnpm_lockfile: None,
                });
            }
        }
    }
    hubs
}

fn maven_hubs(module: &ModuleFile) -> Vec<Hub> {
    let mut bindings: BTreeSet<&str> = BTreeSet::new();
    for call in module.calls_named("use_extension") {
        if call.unpacked {
            continue;
        }
        let bzl = literal(call, "extension_bzl_file", Some(0))
            .ok()
            .flatten()
            .unwrap_or_default();
        let name = literal(call, "extension_name", Some(1))
            .ok()
            .flatten()
            .unwrap_or_default();
        if bzl.contains("rules_jvm_external")
            && bzl.ends_with(MAVEN_EXTENSION)
            && name == "maven"
            && let Some(ref binding) = call.binding
        {
            let _inserted = bindings.insert(binding);
        }
    }
    let mut hubs = Vec::new();
    for call in module.calls() {
        let Some((binding, "install")) = call.name.split_once('.') else {
            continue;
        };
        if !bindings.contains(binding) || call.unpacked {
            continue;
        }
        let Ok(name) = literal(call, "name", None) else {
            continue;
        };
        let Ok(Some(label)) = literal(call, "lock_file", None) else {
            continue;
        };
        if let Ok(path) = workspace_path(&label) {
            hubs.push(Hub {
                name: name.unwrap_or_else(|| "maven".to_owned()),
                lock_path: path,
                lockfile: None,
                pip: false,
                maven: true,
                go: false,
                gems: false,
                pnpm_lockfile: None,
            });
        }
    }
    hubs
}

pub(crate) fn classify(path: &str, hubs: &[Hub]) -> LockKind {
    let gems: Vec<String> = hubs
        .iter()
        .filter(|hub| hub.gems && hub.lock_path == path)
        .map(|hub| hub.name.clone())
        .collect();
    if !gems.is_empty() {
        return LockKind::Ruby(gems);
    }
    let maven: Vec<String> = hubs
        .iter()
        .filter(|hub| hub.maven && hub.lock_path == path)
        .map(|hub| hub.name.clone())
        .collect();
    if !maven.is_empty() {
        return LockKind::Maven(maven);
    }
    let pip: Vec<String> = hubs
        .iter()
        .filter(|hub| hub.pip && hub.lock_path == path)
        .map(|hub| hub.name.clone())
        .collect();
    if !pip.is_empty() {
        return LockKind::Pip(pip);
    }
    let go: Vec<String> = hubs
        .iter()
        .filter(|hub| hub.go && (hub.lock_path == path || hub.lockfile.as_deref() == Some(path)))
        .map(|hub| hub.name.clone())
        .collect();
    if !go.is_empty() {
        return LockKind::Go(go);
    }
    let hubs_second: Vec<Hub> = hubs.iter().filter(|hub| !hub.go).cloned().collect();
    let cargo: Vec<String> = hubs_second
        .iter()
        .filter(|hub| !hub.pip && !hub.maven && hub.lock_path == path)
        .map(|hub| hub.name.clone())
        .collect();
    if !cargo.is_empty() {
        return LockKind::Cargo(cargo);
    }
    let pnpm: Vec<String> = hubs_second
        .iter()
        .filter(|hub| hub.pnpm_lockfile.as_deref() == Some(path))
        .map(|hub| hub.name.clone())
        .collect();
    if !pnpm.is_empty() {
        return LockKind::Pnpm(pnpm);
    }
    LockKind::Unknown
}

fn gem_hubs(module: &ModuleFile) -> Result<Vec<Hub>, dx_error::DxError> {
    let mut bindings: BTreeSet<&str> = BTreeSet::new();
    for call in module.calls_named("use_extension") {
        if call.unpacked {
            return Err(dx_error::DxError::failure(format!(
                "use_extension at MODULE.bazel line {} unpacks its arguments",
                call.line
            )));
        }
        let bzl = literal(call, "extension_bzl_file", Some(0))?.unwrap_or_default();
        let name = literal(call, "extension_name", Some(1))?.unwrap_or_default();
        if bzl.contains("rules_dx")
            && name == "ruby"
            && let Some(ref binding) = call.binding
        {
            let _inserted = bindings.insert(binding);
        }
    }
    let mut hubs = Vec::new();
    for call in module.calls() {
        let Some((binding, "lock")) = call.name.split_once('.') else {
            continue;
        };
        if !bindings.contains(binding) {
            continue;
        }
        if call.unpacked {
            return Err(dx_error::DxError::failure(format!(
                "{} at MODULE.bazel line {} unpacks its arguments",
                call.name, call.line
            )));
        }
        let name = literal(call, "name", None)?.ok_or_else(|| {
            dx_error::DxError::failure({
                format!(
                    "{} at MODULE.bazel line {} has no name",
                    call.name, call.line
                )
            })
        })?;
        let lock = literal(call, "lock", None)?.ok_or_else(|| {
            dx_error::DxError::failure({
                format!(
                    "{} at MODULE.bazel line {} has no lock",
                    call.name, call.line
                )
            })
        })?;
        let lock_second = workspace_path(&lock)?;
        let state = dependency_sets::gemfile_lock()
            .map_err(|error| dx_error::DxError::failure(error.to_string()))?;
        let gemfile_lock = match lock_second.rsplit_once('/') {
            Some((dir, _)) => format!("{dir}/{state}"),
            None => state.to_owned(),
        };
        hubs.push(Hub {
            name,
            lock_path: gemfile_lock,
            lockfile: None,
            pip: false,
            maven: false,
            go: false,
            pnpm_lockfile: None,
            gems: true,
        });
    }
    Ok(hubs)
}
