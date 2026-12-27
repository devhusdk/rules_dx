extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Ordering;
use core::iter;
use serde::Deserialize;
use std::sync::OnceLock;

mod update_set;

pub use update_set::UpdateSet;

const LANGUAGES: &str = include_str!("../languages.json");

const CLASS_ATTRIBUTES: &str = include_str!("../class_attributes.json");

const LOCK_FILES: &str = include_str!("../lock_files.json");

const SOURCE_NAMES: &str = include_str!("../source_extensions.json");

pub const SUPPORTED_ECOSYSTEMS: &str = "uv, npm, bazel, ruby, powershell, cargo, maven, nuget, go, cpan, pub, julia, hex, composer, opam, swiftpm, cabal, dub, fpm, zig, luarocks, ansible, bicep";

const TABLE: &str = include_str!("../ecosystems.json");

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ecosystem {
    Ansible,
    Bazel,
    Bicep,
    Cabal,
    Cargo,
    Composer,
    Cpan,
    Dub,
    Fpm,
    Go,
    Hex,
    Julia,
    LuaRocks,
    Maven,
    Npm,
    Nuget,
    Opam,
    PowerShell,
    Pub,
    Ruby,
    SwiftPm,
    Uv,
    Zig,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Ansible,
    Cc,
    Csharp,
    Dart,
    #[serde(rename = "d")]
    Dlang,
    Elixir,
    Erlang,
    Fortran,
    Fsharp,
    Go,
    Haskell,
    Java,
    Js,
    Julia,
    Kotlin,
    Lua,
    Ocaml,
    Perl,
    Php,
    Powershell,
    Python,
    Ruby,
    Rust,
    Scala,
    Swift,
    Ts,
    Zig,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LanguageRow {
    #[serde(default)]
    depcheck: String,
    ecosystems: Vec<Ecosystem>,
    #[serde(skip)]
    id: Option<Language>,
    #[serde(default)]
    lockfiles: Vec<String>,
    name: String,
    semver: bool,
    #[serde(default)]
    unmanaged_lockfiles: BTreeMap<String, String>,
    #[serde(default)]
    unmanaged_manifests: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LanguageTable {
    languages: Vec<LanguageRow>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    advisory_family: Option<String>,
    alt_manifests: Vec<String>,
    audit: bool,
    check: bool,
    check_backend: String,
    graph_only: bool,
    #[serde(skip)]
    id: Option<Ecosystem>,
    lock_required: bool,
    #[serde(skip)]
    locks: Vec<String>,
    #[serde(default)]
    manifest: String,
    name: String,
    #[serde(default)]
    native_lock: bool,
    osv_source: Option<String>,
    plan_backend: String,
    shared_manifest: bool,
    update: bool,
    uses_repository: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    ecosystems: Vec<Row>,
}

impl Language {
    pub const ALL: [Self; 27] = [
        Self::Rust,
        Self::Python,
        Self::Js,
        Self::Ts,
        Self::Go,
        Self::Java,
        Self::Kotlin,
        Self::Scala,
        Self::Csharp,
        Self::Fsharp,
        Self::Cc,
        Self::Ruby,
        Self::Perl,
        Self::Zig,
        Self::Julia,
        Self::Dart,
        Self::Php,
        Self::Elixir,
        Self::Erlang,
        Self::Fortran,
        Self::Dlang,
        Self::Haskell,
        Self::Swift,
        Self::Powershell,
        Self::Lua,
        Self::Ocaml,
        Self::Ansible,
    ];

    #[must_use]
    #[inline]
    pub fn directory(self) -> &'static str {
        self.row().map_or("", |row| row.name.as_str())
    }

    #[must_use]
    #[inline]
    pub fn ecosystems(self) -> &'static [Ecosystem] {
        self.row().map_or(&[], |row| row.ecosystems.as_slice())
    }

    #[must_use]
    #[inline]
    pub fn name(self) -> &'static str {
        self.row().map_or("", |row| row.depcheck.as_str())
    }

    #[must_use]
    #[inline]
    pub fn of_ecosystem(ecosystem: Ecosystem, prefer: Option<Self>) -> Option<Self> {
        let reads = |row: &&LanguageRow| row.ecosystems.contains(&ecosystem);
        let rows = language_rows();
        prefer
            .and_then(|language| {
                rows.iter()
                    .filter(reads)
                    .find(|row| row.id == Some(language))
            })
            .or_else(|| rows.iter().find(reads))?
            .id
    }

    #[must_use]
    #[inline]
    pub fn parse(text: &str) -> Option<Self> {
        language_rows().iter().find(|row| row.depcheck == text)?.id
    }

    fn row(self) -> Option<&'static LanguageRow> {
        language_rows().iter().find(|row| row.id == Some(self))
    }

    #[must_use]
    #[inline]
    pub fn uses_semver_grammar(self) -> bool {
        self.row().is_some_and(|row| row.semver)
    }
}

impl Ord for Ecosystem {
    #[inline]
    fn clamp(self, min: Self, max: Self) -> Self {
        if self.rank() < min.rank() {
            min
        } else if self.rank() > max.rank() {
            max
        } else {
            self
        }
    }

    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        self.rank().cmp(&other.rank())
    }

    #[inline]
    fn max(self, other: Self) -> Self {
        if other.rank() < self.rank() {
            self
        } else {
            other
        }
    }

    #[inline]
    fn min(self, other: Self) -> Self {
        if other.rank() < self.rank() {
            other
        } else {
            self
        }
    }
}

impl PartialOrd for Ecosystem {
    #[inline]
    fn ge(&self, other: &Self) -> bool {
        self.rank() >= other.rank()
    }

    #[inline]
    fn gt(&self, other: &Self) -> bool {
        self.rank() > other.rank()
    }

    #[inline]
    fn le(&self, other: &Self) -> bool {
        self.rank() <= other.rank()
    }

    #[inline]
    fn lt(&self, other: &Self) -> bool {
        self.rank() < other.rank()
    }

    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ecosystem {
    pub const ALL: [Self; 23] = [
        Self::Uv,
        Self::Npm,
        Self::Bazel,
        Self::Ruby,
        Self::PowerShell,
        Self::Cargo,
        Self::Maven,
        Self::Nuget,
        Self::Go,
        Self::Cpan,
        Self::Pub,
        Self::Julia,
        Self::Hex,
        Self::Composer,
        Self::Dub,
        Self::Fpm,
        Self::Zig,
        Self::LuaRocks,
        Self::Opam,
        Self::SwiftPm,
        Self::Cabal,
        Self::Ansible,
        Self::Bicep,
    ];

    #[must_use]
    #[inline]
    pub fn advisory_family(self) -> Option<&'static str> {
        self.row()?.advisory_family.as_deref()
    }

    #[must_use]
    #[inline]
    pub fn alt_manifests(self) -> &'static [String] {
        self.row().map_or(&[], |row| row.alt_manifests.as_slice())
    }

    #[must_use]
    #[inline]
    pub fn check_backend(self) -> &'static str {
        self.row()
            .map_or("pinned", |row| row.check_backend.as_str())
    }

    #[must_use]
    #[inline]
    pub fn graph_only(self) -> bool {
        self.row().is_some_and(|row| row.graph_only)
    }

    #[must_use]
    #[inline]
    pub fn is_audited(self) -> bool {
        self.row().is_some_and(|row| row.audit)
    }

    #[must_use]
    #[inline]
    pub fn lock_required(self) -> bool {
        self.row().is_some_and(|row| row.lock_required)
    }

    #[must_use]
    #[inline]
    pub fn lockfile(self) -> &'static str {
        self.lockfiles().first().map_or("", String::as_str)
    }

    #[must_use]
    #[inline]
    pub fn lockfiles(self) -> &'static [String] {
        self.row().map_or(&[], |row| row.locks.as_slice())
    }

    #[must_use]
    #[inline]
    pub fn manifest_name(self) -> &'static str {
        self.row().map_or("", |row| row.manifest.as_str())
    }

    #[must_use]
    #[inline]
    pub fn manifest_pattern(self) -> &'static str {
        dx_families::hub(self.name()).map_or_else(|| self.manifest_name(), |hub| &hub.manifest)
    }

    #[must_use]
    #[inline]
    pub fn name(self) -> &'static str {
        self.row().map_or("", |row| row.name.as_str())
    }

    fn operation(self, enabled: impl Fn(&Row) -> bool, label: &'static str) -> &'static str {
        match self.row() {
            Some(row) if enabled(row) => label,
            _ => "pinned",
        }
    }

    #[must_use]
    #[inline]
    pub fn osv_source(self) -> Option<&'static str> {
        self.row()?.osv_source.as_deref()
    }

    #[must_use]
    #[inline]
    pub fn parse(text: &str) -> Option<Self> {
        rows().iter().find(|row| row.name == text)?.id
    }

    #[must_use]
    #[inline]
    pub fn plan_backend(self) -> &'static str {
        self.row().map_or("pinned", |row| row.plan_backend.as_str())
    }

    fn rank(self) -> usize {
        Self::ALL
            .iter()
            .position(|each| *each == self)
            .unwrap_or(usize::MAX)
    }

    #[inline]
    pub fn registry_names(self) -> Vec<&'static str> {
        let mut names: Vec<&'static str> = iter::once(self.manifest_name())
            .chain(self.alt_manifests().iter().map(String::as_str))
            .chain(self.lockfiles().iter().map(String::as_str))
            .filter(|name| !name.is_empty() && !name.contains('*'))
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    fn row(self) -> Option<&'static Row> {
        rows().iter().find(|row| row.id == Some(self))
    }

    #[must_use]
    #[inline]
    pub fn shared_manifest(self) -> bool {
        self.row().is_some_and(|row| row.shared_manifest)
    }

    #[must_use]
    #[inline]
    pub fn supported_audit(self) -> &'static str {
        self.operation(|row| row.audit, "audit")
    }

    #[must_use]
    #[inline]
    pub fn supported_check(self) -> &'static str {
        self.operation(|row| row.check, "check")
    }

    #[must_use]
    #[inline]
    pub fn supported_operations(self) -> String {
        let (check, update, audit) = (
            self.supported_check(),
            self.supported_update(),
            self.supported_audit(),
        );
        if check == "pinned" && update == "pinned" {
            format!("{audit}; check and update report pinned")
        } else {
            format!("{check}, {update}, {audit}")
        }
    }

    #[must_use]
    #[inline]
    pub fn supported_update(self) -> &'static str {
        self.operation(|row| row.update, "update")
    }

    #[must_use]
    #[inline]
    pub fn uses_repository(self) -> bool {
        self.row().is_some_and(|row| row.uses_repository)
    }
}

#[must_use]
#[inline]
pub fn advisory_family_named(family: &str) -> Option<&'static str> {
    rows().iter().find_map(|row| {
        row.advisory_family
            .as_deref()
            .filter(|name| *name == family)
    })
}

fn language_rows() -> &'static [LanguageRow] {
    static LANGUAGES_TABLE: OnceLock<Vec<LanguageRow>> = OnceLock::new();
    LANGUAGES_TABLE.get_or_init(|| parse_language_rows(LANGUAGES).unwrap_or_default())
}

#[must_use]
#[inline]
pub fn osv_source_of_family(family: &str) -> Option<&'static str> {
    rows()
        .iter()
        .find(|row| row.advisory_family.as_deref() == Some(family))?
        .osv_source
        .as_deref()
}

#[must_use]
#[inline]
pub fn name_matches(pattern: &str, name: &str) -> bool {
    let file = pattern.rsplit('/').next().unwrap_or(pattern);
    let Some((prefix, file)) = file.split_once('*') else {
        return file == name;
    };
    let Some(mut rest) = name.strip_prefix(prefix) else {
        return false;
    };
    let (middle, suffix) = file.rsplit_once('*').unwrap_or(("", file));
    for part in middle.split('*') {
        let Some((_, after)) = rest.split_once(part) else {
            return false;
        };
        rest = after;
    }
    rest.ends_with(suffix)
}

#[must_use]
#[inline]
pub fn is_manifest_path(pattern: &str, path: &str) -> bool {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let Some((inner, _)) = pattern.rsplit_once('/') else {
        return name_matches(pattern, name);
    };
    name_matches(pattern, name)
        && folder
            .strip_suffix(inner)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('/'))
}

#[must_use]
#[inline]
pub fn set_folder(path: &str) -> &str {
    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    Ecosystem::ALL
        .into_iter()
        .map(Ecosystem::manifest_pattern)
        .filter(|pattern| is_manifest_path(pattern, path))
        .find_map(|pattern| {
            let (inner, _) = pattern.rsplit_once('/')?;
            Some(folder.strip_suffix(inner)?.trim_end_matches('/'))
        })
        .unwrap_or(folder)
}

#[must_use]
#[inline]
pub fn lock_owner(name: &str) -> Option<&'static str> {
    Ecosystem::ALL
        .into_iter()
        .find(|ecosystem| {
            ecosystem
                .lockfiles()
                .iter()
                .any(|lock| name_matches(lock, name))
        })
        .map(Ecosystem::name)
        .or_else(|| {
            unmanaged_lockfiles()
                .find(|known| name_matches(known.0, name))
                .map(|known| known.1)
        })
        .or_else(|| {
            dx_families::hubs()
                .iter()
                .find(|hub| {
                    hub.lock
                        .iter()
                        .chain(&hub.state)
                        .any(|lock| name_matches(lock, name))
                })
                .map(|hub| hub.ecosystem.as_str())
        })
}

#[must_use]
#[inline]
pub fn class_attributes() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| serde_json::from_str(CLASS_ATTRIBUTES).unwrap_or_default())
}

#[must_use]
#[inline]
pub fn lock_files() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| serde_json::from_str(LOCK_FILES).unwrap_or_default())
}

#[derive(Default, Deserialize)]
struct NameList {
    names: Vec<String>,
    suffixes: Vec<String>,
}

impl NameList {
    fn has(&self, name: &str) -> bool {
        self.names.iter().any(|known| known == name)
            || self
                .suffixes
                .iter()
                .any(|suffix| name != suffix && name.ends_with(suffix.as_str()))
    }
}

#[derive(Default, Deserialize)]
struct SourceNames {
    html_template_engines: Vec<String>,
    languages: BTreeMap<String, Vec<String>>,
    leftovers: BTreeMap<String, NameList>,
}

fn without_extension<'name>(name: &'name str, extension: &str) -> Option<&'name str> {
    name.strip_suffix(extension)?.strip_suffix('.')
}

#[must_use]
#[inline]
pub fn is_generated_source_name(name: &str) -> bool {
    static NAMES: OnceLock<SourceNames> = OnceLock::new();
    let known = NAMES.get_or_init(|| serde_json::from_str(SOURCE_NAMES).unwrap_or_default());
    if let Some(page) = known
        .html_template_engines
        .iter()
        .find_map(|engine| without_extension(name, engine))
    {
        return ["html", "htm"]
            .into_iter()
            .any(|extension| without_extension(page, extension).is_some());
    }
    known.leftovers.values().any(|list| list.has(name))
        || known
            .languages
            .values()
            .flatten()
            .any(|extension| without_extension(name, extension).is_some())
}

#[inline]
pub fn manifest_ecosystems(name: &str) -> impl Iterator<Item = Ecosystem> {
    let shared = name == Ecosystem::Bazel.manifest_name();
    Ecosystem::ALL.into_iter().filter(move |ecosystem| {
        !shared
            && (name_matches(ecosystem.manifest_pattern(), name)
                || ecosystem.alt_manifests().iter().any(|alt| alt == name))
    })
}

#[must_use]
#[inline]
pub fn unmanaged_manifest(name: &str) -> Option<&'static str> {
    language_rows()
        .iter()
        .flat_map(|row| &row.unmanaged_manifests)
        .find(|known| name_matches(known.0, name))
        .map(|known| known.1.as_str())
}

#[inline]
pub fn unmanaged_lockfiles() -> impl Iterator<Item = (&'static str, &'static str)> {
    language_rows().iter().flat_map(|row| {
        row.unmanaged_lockfiles
            .iter()
            .map(|(name, registry)| (name.as_str(), registry.as_str()))
    })
}

fn parse_language_rows(text: &str) -> Result<Vec<LanguageRow>, serde_json::Error> {
    let mut rows = serde_json::from_str::<LanguageTable>(text)?.languages;
    for row in &mut rows {
        if row.depcheck.is_empty() {
            row.depcheck.clone_from(&row.name);
        }
        let name = serde_json::Value::String(row.depcheck.clone());
        row.id = Some(serde_json::from_value(name)?);
    }
    Ok(rows)
}

fn parse_rows(text: &str) -> Result<Vec<Row>, serde_json::Error> {
    let mut rows = serde_json::from_str::<Table>(text)?.ecosystems;
    for row in &mut rows {
        let name = serde_json::Value::String(row.name.clone());
        row.id = Some(serde_json::from_value(name)?);
        let hub = dx_families::hub(&row.name);
        if row.manifest.is_empty() {
            row.manifest = hub.map(|hub| hub.manifest.clone()).unwrap_or_default();
        }
        let (lock, state) = hub.map_or((None, None), |found| {
            (found.lock.as_ref(), found.state.as_ref())
        });
        let hub_locks = if row.native_lock {
            [state, lock]
        } else {
            [lock, state]
        };
        let language_locks = language_rows()
            .iter()
            .filter(|language| {
                row.id
                    .is_some_and(|ecosystem| language.ecosystems.contains(&ecosystem))
            })
            .flat_map(|language| &language.lockfiles);
        let mut seen = BTreeSet::new();
        row.locks = hub_locks
            .into_iter()
            .flatten()
            .chain(language_locks)
            .filter(|found| seen.insert(found.as_str()))
            .cloned()
            .collect();
    }
    Ok(rows)
}

#[must_use]
#[inline]
pub fn pep503_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut separator = false;
    for ch in raw.trim().chars() {
        if matches!(ch, '-' | '_' | '.') {
            separator = true;
            continue;
        }
        if separator && !out.is_empty() {
            out.push('-');
        }
        separator = false;
        out.extend(ch.to_lowercase());
    }
    out
}

fn rows() -> &'static [Row] {
    static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
    ROWS.get_or_init(|| parse_rows(TABLE).unwrap_or_default())
}

#[cfg(test)]
mod tests;
