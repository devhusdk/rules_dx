use std::env::var_os;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use dx_atomic_fs::write_atomic;
use dx_error::DxError;
use dx_error::stdio::eprint_line;
use dx_module_bazel::{ModuleFile, include_rel, load_with_includes};
use dx_path::state::DX_DIR;

use super::AdoptError;
use crate::launcher::RELEASE_ASSETS;
use crate::{LauncherPins, init_apply_command, release_pins};

/// Dx version.
pub const DX_VERSION: &str = "0.0.3";
/// Module version.
pub const MODULE_VERSION: &str = "0.0.3";

/// Module dependency.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleDependency {
    /// Declared.
    pub declared: Option<String>,
    /// Override kind.
    pub override_kind: Option<String>,
    /// Override source.
    pub override_source: Option<String>,
    /// Workspace module.
    pub workspace_module: Option<(String, Option<String>)>,
}

impl ModuleDependency {
    /// Resolved version.
    #[must_use]
    #[inline]
    pub fn resolved_version(&self) -> Option<&str> {
        match (
            self.override_kind.as_deref(),
            self.override_source.as_deref(),
        ) {
            (Some("single_version_override"), Some(version)) if !version.is_empty() => {
                Some(version)
            }
            _ => self.declared.as_deref(),
        }
    }
}

/// Pin is valid.
#[must_use]
#[inline]
pub fn pin_is_valid(pin: &str) -> bool {
    !pin.is_empty() && semver::Version::parse(pin).is_ok()
}

/// Pin rewrite hint.
#[must_use]
#[inline]
pub fn pin_rewrite_hint() -> String {
    "dx init --apply".to_owned()
}

/// Version move hint.
#[must_use]
#[inline]
pub fn version_move_hint(from: &str, to: &str) -> String {
    if version_pin_matches_module(from, to) {
        "dx status".to_owned()
    } else {
        format!("dx upgrade --to {to}")
    }
}

/// Version pin matches module.
#[must_use]
#[inline]
pub fn version_pin_matches_module(dx_version: &str, module_version: &str) -> bool {
    if dx_version.is_empty() || module_version.is_empty() {
        return false;
    }
    let Ok(dx) = semver::Version::parse(dx_version) else {
        return false;
    };
    let Ok(module) = semver::Version::parse(module_version) else {
        return false;
    };
    dx == module
}

/// Read version pin.
///
/// # Errors
///
/// Returns an error when the pin file is missing or unreadable.
#[inline]
pub fn read_version_pin(root: &Path) -> Result<String, AdoptError> {
    let raw = read_pin_file(root)?;
    let first = raw.lines().next().unwrap_or_default();
    Ok(first
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_owned())
}

/// Read version pins.
///
/// # Errors
///
/// Returns an error when the pin file is missing or unreadable.
#[inline]
pub fn read_version_pins(root: &Path) -> Result<LauncherPins, AdoptError> {
    let raw = read_pin_file(root)?;
    LauncherPins::from_pin_lines(raw.lines())
}

fn read_pin_file(root: &Path) -> Result<String, AdoptError> {
    fs::read_to_string(root.join(".dx/pins")).map_err(|err| {
        if err.kind() == ErrorKind::NotFound {
            AdoptError::MissingVersionPin {
                command: init_apply_command(root),
            }
        } else {
            AdoptError::ReadVersionPin {
                detail: format!(".dx/pins: {err}"),
            }
        }
    })
}

/// Write version pin.
///
/// # Errors
///
/// Returns an error when the pins cannot be resolved or written.
#[inline]
pub fn write_version_pin(root: &Path, version: &str) -> Result<(), AdoptError> {
    write_version_pins(root, version, &release_pins(version)?)
}

/// Refresh stale pins.
#[inline]
pub fn refresh_stale_pins<F>(workspace: Option<&Path>, module_version: &str, load_pins: F)
where
    F: FnOnce() -> Result<LauncherPins, AdoptError>,
{
    let Some(root) = workspace else { return };
    if matches!(
        read_version_pin(root),
        Err(AdoptError::MissingVersionPin { command: _command })
    ) {
        return;
    }
    let has_all_hashes = |held: &LauncherPins| {
        RELEASE_ASSETS
            .iter()
            .all(|asset| held.get(asset).is_some_and(|hash| !hash.is_empty()))
    };
    if read_version_pin(root).is_ok_and(|pin| pin == module_version)
        && read_version_pins(root).is_ok_and(|held| has_all_hashes(&held))
    {
        return;
    }
    let Ok(fresh) = load_pins() else { return };
    if !has_all_hashes(&fresh) {
        return;
    }
    if let Err(error) = write_version_pins(root, module_version, &fresh) {
        eprint_line(format_args!("dx: cannot refresh the version pins: {error}"));
    }
}

/// Refresh stale pins from env.
#[inline]
pub fn refresh_stale_pins_from_env() {
    let workspace = var_os("BUILD_WORKSPACE_DIRECTORY").map(PathBuf::from);
    refresh_stale_pins(workspace.as_deref(), MODULE_VERSION, || {
        release_pins(MODULE_VERSION)
    });
}

/// Write version pins.
///
/// # Errors
///
/// Returns an error when the version is empty or the pin file cannot be written.
#[inline]
pub fn write_version_pins(
    root: &Path,
    version: &str,
    pins: &LauncherPins,
) -> Result<(), AdoptError> {
    if version.is_empty() {
        return Err(AdoptError::EmptyVersion);
    }
    let dir = root.join(DX_DIR);
    fs::create_dir_all(&dir).map_err(|err| AdoptError::CreateDxDir {
        detail: err.to_string(),
    })?;
    let text = pins.to_lines(version);
    write_atomic(&dir.join("pins"), text.as_bytes()).map_err(|err| AdoptError::WriteVersionPin {
        detail: err.to_string(),
    })
}

/// Parse module dependency.
///
/// # Errors
///
/// Returns an error when the module file or its includes cannot be loaded.
#[inline]
pub fn parse_module_dependency(
    text: &str,
    read_include: &dyn Fn(&str) -> Result<String, DxError>,
) -> Result<ModuleDependency, DxError> {
    let mut dependency = ModuleDependency {
        declared: None,
        override_kind: None,
        override_source: None,
        workspace_module: None,
    };
    let modules = load_with_includes(text, read_include)
        .map_err(|error| error.into_error(DxError::failure))?;
    for call in modules.iter().flat_map(ModuleFile::calls) {
        let name = call.name.as_str();
        if name == "module" {
            if dependency.workspace_module.is_none()
                && let Some(module_name) = call.str("name")
            {
                dependency.workspace_module = Some((
                    module_name.to_owned(),
                    call.str("version").map(str::to_owned),
                ));
            }
            continue;
        }
        if name == "bazel_dep" {
            if dependency.declared.is_none() && call.str("name") == Some("rules_dx") {
                dependency.declared = call.str("version").map(str::to_owned);
            }
            continue;
        }
        if !name.ends_with("_override")
            || dependency.override_kind.is_some()
            || call.str("module_name") != Some("rules_dx")
        {
            continue;
        }
        let mut source = call.str("path").or_else(|| call.str("remote"));
        let pinned = match (name, source, call.str("commit")) {
            ("git_override", Some(remote), Some(commit)) => Some(format!("{remote}@{commit}")),
            _ => None,
        };
        if source.is_none() {
            source = call.str("version");
        }
        dependency.override_kind = Some(name.to_owned());
        dependency.override_source = pinned.or_else(|| source.map(str::to_owned));
    }
    Ok(dependency)
}

/// Local path overrides.
#[must_use]
#[inline]
pub fn local_path_overrides(text: &str) -> Vec<String> {
    let Ok(module) = ModuleFile::parse(text) else {
        return Vec::new();
    };
    module
        .calls_named("local_path_override")
        .filter_map(|call| call.str("path").map(str::to_owned))
        .collect()
}

/// Read module dependency.
///
/// # Errors
///
/// Returns an error when MODULE.bazel or its includes cannot be read.
#[inline]
pub fn read_module_dependency(root: &Path) -> Result<ModuleDependency, AdoptError> {
    let text = fs::read_to_string(root.join("MODULE.bazel")).map_err(|err| {
        AdoptError::ReadModuleFile {
            detail: err.to_string(),
        }
    })?;
    let read_include = |label: &str| -> Result<String, DxError> {
        let rel = include_rel("", label).map_err(DxError::failure)?;
        fs::read_to_string(root.join(rel))
            .map_err(|err| DxError::infra(format!("cannot read included {label}: {err}")))
    };
    parse_module_dependency(&text, &read_include).map_err(|error| AdoptError::LoadModuleFile {
        detail: error.message().to_owned(),
    })
}

/// Module rules dx version.
#[inline]
pub fn module_rules_dx_version(root: &Path) -> Option<String> {
    let dependency = read_module_dependency(root).ok()?;
    let resolved = dependency
        .resolved_version()
        .filter(|ver| pin_is_valid(ver));
    let declared = dependency
        .declared
        .as_deref()
        .filter(|ver| pin_is_valid(ver));
    resolved.or(declared).map(str::to_owned)
}

/// Module dependency status.
#[must_use]
#[inline]
pub fn module_dependency_status(dependency: &ModuleDependency) -> &'static str {
    if let Some((name, _)) = dependency.workspace_module.as_ref()
        && name == "rules_dx"
    {
        return "ok";
    }
    match dependency.resolved_version() {
        Some(version) if version == MODULE_VERSION => "ok",
        None if dependency.override_kind.is_some() => "ok",
        Some(_) | None => "warn",
    }
}

/// Render module dependency.
#[must_use]
#[inline]
pub fn render_module_dependency(dependency: &ModuleDependency) -> String {
    if let Some((name, version)) = dependency.workspace_module.as_ref()
        && name == "rules_dx"
    {
        return version.as_ref().map_or_else(
            || "rules_dx unknown version (workspace module)".to_owned(),
            |ver| format!("rules_dx {ver} (workspace module)"),
        );
    }
    match (
        dependency.declared.as_ref(),
        dependency.override_kind.as_ref(),
        dependency.override_source.as_ref(),
    ) {
        (Some(version), None, _) => format!("rules_dx {version}"),
        (Some(version), Some(kind), Some(source)) => {
            format!("rules_dx {version} via {kind} {source}")
        }
        (Some(version), Some(kind), None) => format!("rules_dx {version} via {kind}"),
        (None, Some(kind), Some(source)) if kind == "single_version_override" => {
            format!("rules_dx {source} via {kind}")
        }
        (None, Some(kind), Some(source)) => {
            format!("rules_dx unknown version via {kind} {source}")
        }
        (None, Some(kind), None) => format!("rules_dx unknown version via {kind}"),
        (None, None, _) => "unknown (no rules_dx dependency in MODULE.bazel)".to_owned(),
    }
}

#[cfg(test)]
pub(crate) fn repo_text(path: &str) -> String {
    use std::env::var;

    let source = var("TEST_SRCDIR").expect("TEST_SRCDIR is set under Bazel");
    let workspace = var("TEST_WORKSPACE").expect("TEST_WORKSPACE is set under Bazel");
    fs::read_to_string(Path::new(&source).join(workspace).join(path))
        .unwrap_or_else(|error| panic!("{path} ships as test data: {error}"))
}

#[cfg(test)]
pub(crate) fn repo_module_version() -> String {
    let module = ModuleFile::parse(&repo_text("MODULE.bazel")).expect("MODULE.bazel parses");
    let call = module
        .calls_named("module")
        .next()
        .expect("MODULE.bazel has a module() call");
    call.str("version")
        .expect("module() has a literal version argument")
        .to_owned()
}

#[cfg(test)]
pub(crate) mod consumer_setup {
    use dx_module_bazel::{Call, ModuleFile, Value};

    #[derive(Clone, Debug, Eq, PartialEq)]
    pub(crate) struct ConsumerSetup {
        pub(crate) deps: Vec<(String, String)>,
        pub(crate) extensions: Vec<(String, String)>,
        pub(crate) registered: Vec<String>,
        pub(crate) repo_names: Vec<(String, String)>,
        pub(crate) repos: Vec<(String, String)>,
        pub(crate) tags: Vec<Call>,
    }

    impl ConsumerSetup {
        pub(crate) fn dep_version(&self, name: &str) -> Option<&str> {
            self.deps
                .iter()
                .find(|&entry| {
                    let dep = &entry.0;
                    dep == name
                })
                .map(|entry| {
                    let version = &entry.1;
                    version.as_str()
                })
        }

        pub(crate) fn repo_name(&self, name: &str) -> Option<&str> {
            self.repo_names
                .iter()
                .find(|&entry| {
                    let dep = &entry.0;
                    dep == name
                })
                .map(|entry| {
                    let repo = &entry.1;
                    repo.as_str()
                })
        }

        fn tag(&self, tag: &str) -> Option<&Call> {
            self.tags.iter().find(|call| call.name == tag)
        }

        pub(crate) fn tag_arg(&self, tag: &str, key: &str) -> Option<String> {
            self.tag(tag)
                .and_then(|call| call.str(key))
                .map(str::to_owned)
        }

        pub(crate) fn tag_list_arg(&self, tag: &str, key: &str) -> Vec<String> {
            self.tag(tag)
                .map(|call| call.str_list(key).into_iter().map(str::to_owned).collect())
                .unwrap_or_default()
        }
    }

    fn literal(value: &Value) -> Option<String> {
        match *value {
            Value::Str(ref literal) => Some(literal.value.clone()),
            Value::List(_) | Value::Dict(_) | Value::Ident(_) | Value::Computed { .. } => None,
        }
    }

    pub(crate) fn parse_consumer_setup(text: &str) -> ConsumerSetup {
        let mut setup = ConsumerSetup {
            deps: Vec::new(),
            extensions: Vec::new(),
            registered: Vec::new(),
            repo_names: Vec::new(),
            repos: Vec::new(),
            tags: Vec::new(),
        };
        let Ok(module) = ModuleFile::parse(text) else {
            return setup;
        };
        for call in module.calls() {
            match call.name.as_str() {
                "bazel_dep" => {
                    if let (Some(dep), Some(version)) = (call.str("name"), call.str("version")) {
                        setup.deps.push((dep.to_owned(), version.to_owned()));
                        if let Some(repo) = call.str("repo_name") {
                            setup.repo_names.push((dep.to_owned(), repo.to_owned()));
                        }
                    }
                }
                "use_extension" => {
                    if let [first, second, ..] = call.positional.as_slice()
                        && let (Some(label), Some(tag)) = (literal(first), literal(second))
                    {
                        setup.extensions.push((label, tag));
                    }
                }
                "use_repo" => {
                    if let &[Value::Ident(ref var), ref repos @ ..] = call.positional.as_slice() {
                        for repo in repos.iter().filter_map(literal) {
                            setup.repos.push((var.clone(), repo));
                        }
                    }
                }
                "register_toolchains" => {
                    setup
                        .registered
                        .extend(call.positional.iter().filter_map(literal));
                }
                name if name.contains('.') => setup.tags.push(call.clone()),
                _ => {}
            }
        }
        setup
    }
}

#[cfg(test)]
mod tests {
    use std::env::temp_dir;
    use std::process;

    use dx_module_bazel::Call;

    use super::consumer_setup::parse_consumer_setup;
    use super::*;

    fn full_pins() -> LauncherPins {
        let lines: Vec<String> = RELEASE_ASSETS
            .iter()
            .map(|asset| format!("{}  {asset}\n", "a".repeat(64)))
            .collect();
        let text = lines.concat();
        LauncherPins::from_sha256sums(&text).expect("pins")
    }

    fn pins_dir(content: Option<&str>) -> dx_test_scratch::TempDir {
        let dir = dx_test_scratch::scratch("refresh-pins").unwrap();
        if let Some(content) = content {
            dx_test_scratch::write(dir.path(), ".dx/pins", content).unwrap();
        }
        dir
    }

    fn pins_text(dir: &dx_test_scratch::TempDir) -> Option<String> {
        fs::read_to_string(dir.path().join(".dx/pins")).ok()
    }

    #[test]
    fn refresh_rewrites_a_stale_pin_file() {
        let dir = pins_dir(Some("1.0.0\n"));
        refresh_stale_pins(Some(dir.path()), "2.0.0", || Ok(full_pins()));
        assert_eq!(pins_text(&dir).unwrap(), full_pins().to_lines("2.0.0"));
    }

    #[test]
    fn refresh_leaves_the_tree_alone_when_it_cannot_help() {
        let dir = pins_dir(Some("1.0.0\n"));
        refresh_stale_pins(Some(dir.path()), "2.0.0", || Ok(LauncherPins::unreleased()));
        refresh_stale_pins(Some(dir.path()), "2.0.0", || Err(AdoptError::EmptyVersion));
        refresh_stale_pins(None, "2.0.0", || Ok(full_pins()));
        assert_eq!(pins_text(&dir).unwrap(), "1.0.0\n");
        let missing = pins_dir(None);
        refresh_stale_pins(Some(missing.path()), "2.0.0", || Ok(full_pins()));
        assert_eq!(pins_text(&missing), None);
        let bare = pins_dir(Some("2.0.0\n"));
        refresh_stale_pins(
            Some(bare.path()),
            "2.0.0",
            || Ok(LauncherPins::unreleased()),
        );
        assert_eq!(pins_text(&bare).unwrap(), "2.0.0\n");
    }

    #[test]
    fn refresh_skips_a_current_file_without_reading_pins() {
        let text = full_pins().to_lines("2.0.0");
        let dir = pins_dir(Some(&text));
        refresh_stale_pins(Some(dir.path()), "2.0.0", || panic!("pins read"));
        assert_eq!(pins_text(&dir).unwrap(), text);
    }

    #[test]
    fn refresh_heals_a_bare_version_line() {
        let dir = pins_dir(Some("2.0.0\n"));
        refresh_stale_pins(Some(dir.path()), "2.0.0", || Ok(full_pins()));
        assert_eq!(pins_text(&dir).unwrap(), full_pins().to_lines("2.0.0"));
    }

    #[test]
    fn pin_holds_only_on_equal_nonempty_versions() {
        assert!(version_pin_matches_module("1.2.3", "1.2.3"));
        assert!(!version_pin_matches_module("1.2.3", "1.2.4"));
        assert!(!version_pin_matches_module("", ""));
        assert!(!version_pin_matches_module("1.2.3", ""));
        assert!(!version_pin_matches_module("abc", "abc"));
        assert!(!version_pin_matches_module("v1.2.3", "v1.2.3"));
        assert!(!version_pin_matches_module("1.2", "1.2"));
        assert!(version_pin_matches_module("1.2.3-alpha.1", "1.2.3-alpha.1"));
        assert!(!version_pin_matches_module(
            "1.2.3-alpha.1",
            "1.2.3-alpha.2"
        ));
        assert!(!version_pin_matches_module("1.2.3", "1.2.3-alpha.1"));
    }

    #[test]
    fn pin_is_valid_requires_semver() {
        assert!(pin_is_valid("1.2.3"));
        assert!(pin_is_valid("1.2.3-alpha.1"));
        assert!(!pin_is_valid(""));
        assert!(!pin_is_valid("v1.2.3"));
        assert!(!pin_is_valid("1.2"));
    }

    #[test]
    fn delivered_version_matches_module() {
        let module_version = repo_module_version();
        assert_eq!(DX_VERSION, module_version);
        assert_eq!(MODULE_VERSION, module_version);
        assert!(version_pin_matches_module(DX_VERSION, MODULE_VERSION));
    }

    fn no_includes(label: &str) -> Result<String, DxError> {
        Err(DxError::failure(format!("unexpected include {label}")))
    }

    fn dep(text: &str) -> ModuleDependency {
        parse_module_dependency(text, &no_includes).expect("parses")
    }

    #[test]
    fn module_dependency_reads_includes_and_fails_loudly() {
        let read = |_: &str| -> Result<String, DxError> {
            Ok("bazel_dep(name = \"rules_dx\", version = \"1.2.3\")\ngit_override(module_name = \"rules_dx\", remote = \"https://example.test/dx\", commit = \"abc123\")\n".to_owned())
        };
        let included =
            parse_module_dependency("include(\"//:dx.MODULE.bazel\")\n", &read).expect("parses");
        assert_eq!(
            render_module_dependency(&included),
            "rules_dx 1.2.3 via git_override https://example.test/dx@abc123"
        );
        let failing = |label: &str| -> Result<String, DxError> {
            Err(DxError::infra(format!(
                "cannot read included {label}: gone"
            )))
        };
        let error = parse_module_dependency("include(\"//:dx.MODULE.bazel\")\n", &failing)
            .expect_err("fails");
        assert!(error.message().contains("cannot read included"), "{error}");
    }

    #[test]
    fn module_dependency_names_self_declared_and_overrides() {
        let me = dep("module(name = \"rules_dx\", version = \"0.0.0\")\n");
        assert_eq!(
            me.workspace_module,
            Some(("rules_dx".to_owned(), Some("0.0.0".to_owned())))
        );
        assert_eq!(
            render_module_dependency(&me),
            "rules_dx 0.0.0 (workspace module)"
        );
        let bare = dep("module(name = \"rules_dx\")\n");
        assert_eq!(
            render_module_dependency(&bare),
            "rules_dx unknown version (workspace module)"
        );
        let consumer =
            dep("module(name = \"demo\")\nbazel_dep(name = \"rules_dx\", version = \"1.2.3\")\n");
        assert_eq!(consumer.declared, Some("1.2.3".to_owned()));
        assert_eq!(consumer.override_kind, None);
        assert_eq!(render_module_dependency(&consumer), "rules_dx 1.2.3");
        let local = dep(
            "module(name = \"demo\")\nbazel_dep(name = \"rules_dx\", version = \"1.2.3\")\nlocal_path_override(module_name = \"rules_dx\", path = \"../rules_dx\")\n",
        );
        assert_eq!(local.override_kind, Some("local_path_override".to_owned()));
        assert_eq!(local.override_source, Some("../rules_dx".to_owned()));
        assert_eq!(
            render_module_dependency(&local),
            "rules_dx 1.2.3 via local_path_override ../rules_dx"
        );
        let git = dep(
            "module(name = \"demo\")\ngit_override(module_name = \"rules_dx\", remote = \"https://example.test/dx\", commit = \"abc123\")\n",
        );
        assert_eq!(
            render_module_dependency(&git),
            "rules_dx unknown version via git_override https://example.test/dx@abc123"
        );
        let single = dep(
            "module(name = \"demo\")\nsingle_version_override(module_name = \"rules_dx\", version = \"2.0.0\")\n",
        );
        assert_eq!(
            render_module_dependency(&single),
            "rules_dx 2.0.0 via single_version_override"
        );
        assert_eq!(module_dependency_status(&me), "ok");
        assert_eq!(module_dependency_status(&bare), "ok");
        assert_eq!(module_dependency_status(&consumer), "warn");
        assert_eq!(module_dependency_status(&local), "warn");
        assert_eq!(module_dependency_status(&git), "ok");
        assert_eq!(module_dependency_status(&single), "warn");
        assert_eq!(single.resolved_version(), Some("2.0.0"));
        assert_eq!(git.resolved_version(), None);
        assert_eq!(local.resolved_version(), Some("1.2.3"));
    }

    #[test]
    fn module_dependency_status_follows_module_version() {
        let pinned = dep(&format!(
            "module(name = \"demo\")\nsingle_version_override(module_name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"
        ));
        assert_eq!(module_dependency_status(&pinned), "ok");
        let replaced = dep(&format!(
            "module(name = \"demo\")\nbazel_dep(name = \"rules_dx\", version = \"1.2.3\")\nsingle_version_override(module_name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"
        ));
        assert_eq!(module_dependency_status(&replaced), "ok");
        let skewed = dep(&format!(
            "module(name = \"demo\")\nbazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\nsingle_version_override(module_name = \"rules_dx\", version = \"2.0.0\")\n"
        ));
        assert_eq!(module_dependency_status(&skewed), "warn");
        let patched = dep(&format!(
            "module(name = \"demo\")\nbazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\nsingle_version_override(module_name = \"rules_dx\", patch_strip = 1)\n"
        ));
        assert_eq!(module_dependency_status(&patched), "ok");
        let blank = dep(&format!(
            "module(name = \"demo\")\nbazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\nsingle_version_override(module_name = \"rules_dx\", version = \"\")\n"
        ));
        assert_eq!(blank.resolved_version(), Some(MODULE_VERSION));
        assert_eq!(module_dependency_status(&blank), "ok");
        let matching = dep(&format!(
            "module(name = \"demo\")\nbazel_dep(name = \"rules_dx\", version = \"{MODULE_VERSION}\")\n"
        ));
        assert_eq!(module_dependency_status(&matching), "ok");
        let none = dep("module(name = \"demo\")\n");
        assert_eq!(module_dependency_status(&none), "warn");
    }

    #[test]
    fn local_path_overrides_lists_every_override_path() {
        let paths = local_path_overrides(
            "module(name = \"demo\")\nlocal_path_override(module_name = \"a\", path = \"../a\")\ngit_override(module_name = \"b\", remote = \"r\")\nlocal_path_override(module_name = \"c\", path = \"third_party/c\")\n",
        );
        assert_eq!(paths, vec!["../a".to_owned(), "third_party/c".to_owned()]);
        assert_eq!(local_path_overrides("not starlark ("), Vec::<String>::new());
    }

    #[test]
    fn module_dependency_ignores_noise_and_unknowns() {
        let noisy = dep(
            "# leading comment\nmodule( name = 'demo' ) # trailing\nbazel_dep(name = \"rules_cc\", version = \"0.2.22\")\nbazel_dep(\n    name = \"rules_dx\",\n    version = \"1.2.3\", # pinned\n)\nlocal_path_override(module_name = \"other\", path = \"elsewhere\")\n",
        );
        assert_eq!(noisy.workspace_module, Some(("demo".to_owned(), None)));
        assert_eq!(noisy.declared, Some("1.2.3".to_owned()));
        assert_eq!(noisy.override_kind, None);
        assert_eq!(render_module_dependency(&noisy), "rules_dx 1.2.3");
        let quoted = dep(
            "module(name = \"demo # not a comment\")\nbazel_dep(name = \"rules_dx\", version = \"1.2.3#kept\")\n",
        );
        assert_eq!(quoted.declared, Some("1.2.3#kept".to_owned()));
        let empty = dep("");
        assert_eq!(empty.declared, None);
        assert_eq!(
            render_module_dependency(&empty),
            "unknown (no rules_dx dependency in MODULE.bazel)"
        );
        let _error =
            parse_module_dependency("bazel_dep(name = \"rules_dx\"", &no_includes).unwrap_err();
        let root = temp_dir().join(format!("dx-adopt-moduledep-{}-missing", process::id()));
        dx_atomic_fs::discard_dir(&root);
        fs::create_dir_all(&root).expect("dir");
        assert!(matches!(
            read_module_dependency(&root),
            Err(AdoptError::ReadModuleFile { detail: _detail })
        ));
        fs::create_dir_all(root.join("MODULE.bazel")).expect("module dir");
        assert!(matches!(
            read_module_dependency(&root),
            Err(AdoptError::ReadModuleFile { detail: _detail })
        ));
        dx_atomic_fs::discard_dir(&root);
    }

    #[test]
    fn module_dependency_reads_only_real_literal_declarations() {
        let fake = dep(
            "\"\"\"bazel_dep(name = \"rules_dx\", version = \"9.9.9\")\"\"\"\n# bazel_dep(name = \"rules_dx\", version = \"8.8.8\")\nNOTE = 'local_path_override(module_name = \"rules_dx\", path = \"x\")'\nmodule(name = 'demo')\n",
        );
        assert_eq!(fake.declared, None);
        assert_eq!(fake.override_kind, None);
        assert_eq!(fake.workspace_module, Some(("demo".to_owned(), None)));
        let multiline = dep(
            "bazel_dep(\n    version = '''1.2.3''',  # ) ( \" '\n    repo_name = \"dx\",\n    name = 'rules_dx',\n)\ngit_override(\n    commit = \"abc123\",\n    module_name = \"rules_dx\",\n    remote = \"https://example.test/dx\",\n)\n",
        );
        assert_eq!(
            render_module_dependency(&multiline),
            "rules_dx 1.2.3 via git_override https://example.test/dx@abc123"
        );
        let computed = dep("V = \"1.2.3\"\nbazel_dep(name = \"rules_dx\", version = V)\n");
        assert_eq!(computed.declared, None);
        assert_eq!(
            render_module_dependency(&computed),
            "unknown (no rules_dx dependency in MODULE.bazel)"
        );
        let unterminated = parse_module_dependency(
            "bazel_dep(name = \"rules_dx\", version = \"1.2.3\")\nbazel_dep(name = \"x\", version = \"1.0.0\"\n",
            &no_includes,
        );
        let _error = unterminated.unwrap_err();
    }

    #[test]
    fn consumer_setup_parses_the_default_snippet_shape() {
        let setup = parse_consumer_setup(
            "# Add to MODULE.bazel.\nmodule(name = \"demo\")\n\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\nbazel_dep(name = \"rules_cc\", version = \"0.2.22\")\nbazel_dep(name = \"llvm\", version = \"0.8.19\")\nbazel_dep(name = 'rules_rust', version = '0.75.0')\n\nrust = use_extension(\"@rules_rust//rust:extensions.bzl\", \"rust\")\nrust.toolchain(\n    edition = \"2021\",\n    rustfmt_version = \"1.90.0\",\n    versions = [\"1.90.0\"],\n)\nuse_repo(\n    rust,\n    \"rust_toolchains\",\n)\n\nregister_toolchains(\"@llvm//toolchain:all\")\nregister_toolchains('@rust_toolchains//:all')\n",
        );
        assert_eq!(
            setup.deps,
            vec![
                ("rules_dx".to_owned(), "0.0.0".to_owned()),
                ("rules_cc".to_owned(), "0.2.22".to_owned()),
                ("llvm".to_owned(), "0.8.19".to_owned()),
                ("rules_rust".to_owned(), "0.75.0".to_owned()),
            ]
        );
        assert_eq!(
            setup.extensions,
            vec![(
                "@rules_rust//rust:extensions.bzl".to_owned(),
                "rust".to_owned()
            )]
        );
        assert_eq!(
            setup.repos,
            vec![("rust".to_owned(), "rust_toolchains".to_owned())]
        );
        assert_eq!(
            setup.registered,
            vec![
                "@llvm//toolchain:all".to_owned(),
                "@rust_toolchains//:all".to_owned(),
            ]
        );
        assert_eq!(
            setup.tag_arg("rust.toolchain", "edition").as_deref(),
            Some("2021")
        );
        assert_eq!(
            setup
                .tag_arg("rust.toolchain", "rustfmt_version")
                .as_deref(),
            Some("1.90.0")
        );
        assert_eq!(
            setup.tag_list_arg("rust.toolchain", "versions"),
            vec!["1.90.0".to_owned()]
        );
        assert_eq!(setup.dep_version("llvm"), Some("0.8.19"));
        assert_eq!(setup.dep_version("missing"), None);
        assert_eq!(setup.tag_arg("rust.toolchain", "missing"), None);
        assert_eq!(
            setup.tag_list_arg("rust.toolchain", "missing"),
            Vec::<String>::new()
        );
        assert_eq!(
            setup.tag_list_arg("missing.tag", "versions"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn consumer_setup_records_repo_name_renames() {
        let setup = parse_consumer_setup(
            "bazel_dep(name = \"rules_dx\", version = \"0.0.0\", repo_name = \"my_dx\")\nbazel_dep(name = 'rules_cc', version = '0.2.22')\n",
        );
        assert_eq!(
            setup.repo_names,
            vec![("rules_dx".to_owned(), "my_dx".to_owned())]
        );
        assert_eq!(setup.repo_name("rules_dx"), Some("my_dx"));
        assert_eq!(setup.repo_name("rules_cc"), None);
        assert_eq!(setup.repo_name("missing"), None);
        assert_eq!(setup.dep_version("rules_dx"), Some("0.0.0"));
    }

    #[test]
    fn consumer_setup_ignores_assignments_and_unknown_calls() {
        let setup = parse_consumer_setup(
            "rust = use_extension(\"@rules_rust//rust:extensions.bzl\", \"rust\")\nsingle_version_override(module_name = \"rules_dx\", version = \"0.0.0\")\nbazel_dep(name = \"rules_dx\")\nregister_toolchains()\n",
        );
        assert_eq!(
            setup.extensions,
            vec![(
                "@rules_rust//rust:extensions.bzl".to_owned(),
                "rust".to_owned()
            )]
        );
        assert_eq!(setup.deps, Vec::<(String, String)>::new());
        assert_eq!(setup.registered, Vec::<String>::new());
        assert_eq!(setup.tags, Vec::<Call>::new());
    }
}
