//! Ecosystems.

extern crate alloc;

use core::cmp::Ordering;
use core::iter;
use serde::Deserialize;
use std::sync::OnceLock;

const LANGUAGES: &str = include_str!("../languages.json");

/// Supported ecosystems.
pub const SUPPORTED_ECOSYSTEMS: &str = "uv, npm, bazel, ruby, powershell, cargo, maven, nuget, go, cpan, pub, julia, hex, composer, opam, swiftpm, cabal, dub, fpm, zig, luarocks, ansible, bicep";

const TABLE: &str = include_str!("../ecosystems.json");

/// Ecosystem.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ecosystem {
    /// Ansible.
    Ansible,
    /// Bazel.
    Bazel,
    /// Bicep.
    Bicep,
    /// Cabal.
    Cabal,
    /// Cargo.
    Cargo,
    /// Composer.
    Composer,
    /// Cpan.
    Cpan,
    /// Dub.
    Dub,
    /// Fpm.
    Fpm,
    /// Go.
    Go,
    /// Hex.
    Hex,
    /// Julia.
    Julia,
    /// Lua rocks.
    LuaRocks,
    /// Maven.
    Maven,
    /// Npm.
    Npm,
    /// Nuget.
    Nuget,
    /// Opam.
    Opam,
    /// Power shell.
    PowerShell,
    /// Pub.
    Pub,
    /// Ruby.
    Ruby,
    /// Swift pm.
    SwiftPm,
    /// Uv.
    Uv,
    /// Zig.
    Zig,
}

/// Language.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// Ansible.
    Ansible,
    /// Cc.
    Cc,
    /// Csharp.
    Csharp,
    /// Dart.
    Dart,
    /// D.
    #[serde(rename = "d")]
    Dlang,
    /// Elixir.
    Elixir,
    /// Erlang.
    Erlang,
    /// Fortran.
    Fortran,
    /// Fsharp.
    Fsharp,
    /// Go.
    Go,
    /// Haskell.
    Haskell,
    /// Java.
    Java,
    /// Js.
    Js,
    /// Julia.
    Julia,
    /// Kotlin.
    Kotlin,
    /// Lua.
    Lua,
    /// Ocaml.
    Ocaml,
    /// Perl.
    Perl,
    /// Php.
    Php,
    /// Powershell.
    Powershell,
    /// Python.
    Python,
    /// Ruby.
    Ruby,
    /// Rust.
    Rust,
    /// Scala.
    Scala,
    /// Swift.
    Swift,
    /// Ts.
    Ts,
    /// Zig.
    Zig,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LanguageRow {
    depcheck: String,
    ecosystems: Vec<Ecosystem>,
    #[serde(skip)]
    id: Option<Language>,
    name: String,
    semver: bool,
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
    license_audit: bool,
    lock_required: bool,
    lockfiles: Option<Vec<String>>,
    #[serde(skip)]
    locks: Vec<String>,
    #[serde(default)]
    manifest: String,
    name: String,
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
    /// All.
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

    /// Directory.
    #[must_use]
    #[inline]
    pub fn directory(self) -> &'static str {
        self.row().map_or("", |row| row.name.as_str())
    }

    /// Ecosystems.
    #[must_use]
    #[inline]
    pub fn ecosystems(self) -> &'static [Ecosystem] {
        self.row().map_or(&[], |row| row.ecosystems.as_slice())
    }

    /// Name.
    #[must_use]
    #[inline]
    pub fn name(self) -> &'static str {
        self.row().map_or("", |row| row.depcheck.as_str())
    }

    /// Of ecosystem.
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

    /// Parse.
    #[must_use]
    #[inline]
    pub fn parse(text: &str) -> Option<Self> {
        language_rows().iter().find(|row| row.depcheck == text)?.id
    }

    fn row(self) -> Option<&'static LanguageRow> {
        language_rows().iter().find(|row| row.id == Some(self))
    }

    /// Uses semver grammar.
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
    /// All.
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

    /// Advisory family.
    #[must_use]
    #[inline]
    pub fn advisory_family(self) -> Option<&'static str> {
        self.row()?.advisory_family.as_deref()
    }

    /// Alt manifests.
    #[must_use]
    #[inline]
    pub fn alt_manifests(self) -> &'static [String] {
        self.row().map_or(&[], |row| row.alt_manifests.as_slice())
    }

    /// Check backend.
    #[must_use]
    #[inline]
    pub fn check_backend(self) -> &'static str {
        self.row()
            .map_or("pinned", |row| row.check_backend.as_str())
    }

    /// Graph only.
    #[must_use]
    #[inline]
    pub fn graph_only(self) -> bool {
        self.row().is_some_and(|row| row.graph_only)
    }

    /// License audit.
    #[must_use]
    #[inline]
    pub fn license_audit(self) -> bool {
        self.row().is_some_and(|row| row.license_audit)
    }

    /// Lock required.
    #[must_use]
    #[inline]
    pub fn lock_required(self) -> bool {
        self.row().is_some_and(|row| row.lock_required)
    }

    /// Lockfile.
    #[must_use]
    #[inline]
    pub fn lockfile(self) -> &'static str {
        self.lockfiles().first().map_or("", String::as_str)
    }

    /// Lockfiles.
    #[must_use]
    #[inline]
    pub fn lockfiles(self) -> &'static [String] {
        self.row().map_or(&[], |row| row.locks.as_slice())
    }

    /// Manifest name.
    #[must_use]
    #[inline]
    pub fn manifest_name(self) -> &'static str {
        self.row().map_or("", |row| row.manifest.as_str())
    }

    /// Name.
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

    /// Osv source.
    #[must_use]
    #[inline]
    pub fn osv_source(self) -> Option<&'static str> {
        self.row()?.osv_source.as_deref()
    }

    /// Parse.
    #[must_use]
    #[inline]
    pub fn parse(text: &str) -> Option<Self> {
        rows().iter().find(|row| row.name == text)?.id
    }

    /// Plan backend.
    #[must_use]
    #[inline]
    pub fn plan_backend(self) -> &'static str {
        self.row().map_or("pinned", |row| row.plan_backend.as_str())
    }

    /// Position in `ALL`, which fixes the order users see.
    fn rank(self) -> usize {
        Self::ALL
            .iter()
            .position(|each| *each == self)
            .unwrap_or(usize::MAX)
    }

    /// Registry names.
    #[inline]
    pub fn registry_names(self) -> Vec<&'static str> {
        let hub = dx_families::hub(self.name());
        let mut names: Vec<&'static str> = iter::once(self.manifest_name())
            .chain(self.alt_manifests().iter().map(String::as_str))
            .chain(self.lockfiles().iter().map(String::as_str))
            .chain(hub.and_then(|hub| hub.lock.as_deref()))
            .chain(hub.and_then(|hub| hub.state.as_deref()))
            .filter(|name| !name.is_empty() && !name.contains('*'))
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    fn row(self) -> Option<&'static Row> {
        rows().iter().find(|row| row.id == Some(self))
    }

    /// Shared manifest.
    #[must_use]
    #[inline]
    pub fn shared_manifest(self) -> bool {
        self.row().is_some_and(|row| row.shared_manifest)
    }

    /// Supported audit.
    #[must_use]
    #[inline]
    pub fn supported_audit(self) -> &'static str {
        self.operation(|row| row.audit, "audit")
    }

    /// Supported check.
    #[must_use]
    #[inline]
    pub fn supported_check(self) -> &'static str {
        self.operation(|row| row.check, "check")
    }

    /// Supported operations.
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

    /// Supported update.
    #[must_use]
    #[inline]
    pub fn supported_update(self) -> &'static str {
        self.operation(|row| row.update, "update")
    }

    /// Uses repository.
    #[must_use]
    #[inline]
    pub fn uses_repository(self) -> bool {
        self.row().is_some_and(|row| row.uses_repository)
    }
}

/// Advisory family named.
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

/// Osv source of family.
#[must_use]
#[inline]
pub fn osv_source_of_family(family: &str) -> Option<&'static str> {
    rows()
        .iter()
        .find(|row| row.advisory_family.as_deref() == Some(family))?
        .osv_source
        .as_deref()
}

fn parse_language_rows(text: &str) -> Result<Vec<LanguageRow>, serde_json::Error> {
    let mut rows = serde_json::from_str::<LanguageTable>(text)?.languages;
    for row in &mut rows {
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
        row.locks = match (&row.lockfiles, hub) {
            (Some(names), _) => names.clone(),
            (None, Some(hub)) => hub.lock.iter().cloned().collect(),
            (None, None) => Vec::new(),
        };
    }
    Ok(rows)
}

/// Pep503 name.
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
