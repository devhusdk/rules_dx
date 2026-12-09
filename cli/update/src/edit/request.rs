#[path = "request_cargo.rs"]
mod cargo;
#[path = "request_opam.rs"]
mod opam;
#[path = "request_plans.rs"]
pub(crate) mod plans;
#[path = "request_pyproject.rs"]
pub(crate) mod pyproject;

use super::gha::WORKFLOW_DIR;
use super::sets::UpdateSet;
use super::version::{self, VersionError, WidenVersion};
use crate::pins;
use cargo::plan_cargo_toml;
use dx_adopt::lock_hubs;
use opam::plan_opam;
use plans::{
    is_target_shape, plan_bazelversion, plan_cabal, plan_composer_json, plan_cpanfile,
    plan_gemfile, plan_github_workflow, plan_go_mod, plan_julia_project, plan_maven_module_bazel,
    plan_mix_exs, plan_module_bazel, plan_oci_pull, plan_package_json, plan_package_swift,
    plan_paket_dependencies, plan_pubspec, validate_package,
};
use pyproject::plan_pyproject_toml;

#[derive(Clone, Debug, Eq, PartialEq)]
/// Update request.
pub struct UpdateRequest {
    configured: Option<ConfiguredSet>,
    manifest: Option<String>,
    package: String,
    raw_version: String,
    resolved_pins: Option<String>,
    resolved_tag: Option<String>,
    selector: String,
    set: UpdateSet,
    version: WidenVersion,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// Configured kind.
pub enum ConfiguredKind {
    /// The Bazel variant.
    Bazel,
    /// The Cabal variant.
    Cabal,
    /// The Cargo variant.
    Cargo,
    /// The Composer variant.
    Composer,
    /// The Cpan variant.
    Cpan,
    /// The Go variant.
    Go,
    /// The Hex variant.
    Hex,
    /// The Julia variant.
    Julia,
    /// The Maven variant.
    Maven,
    /// The Npm variant.
    Npm,
    /// The Nuget variant.
    Nuget,
    /// The Opam variant.
    Opam,
    /// The Pub variant.
    Pub,
    /// The Ruby variant.
    Ruby,
    /// The `SwiftPm` variant.
    SwiftPm,
    /// The Uv variant.
    Uv,
}

impl ConfiguredKind {
    #[must_use]
    /// Grammar.
    #[inline]
    pub const fn grammar(self) -> UpdateSet {
        match self {
            Self::Cargo => UpdateSet::Cargo,
            Self::Maven => UpdateSet::Maven,
            Self::Nuget => UpdateSet::NuGet,
            Self::Go => UpdateSet::Go,
            Self::Ruby => UpdateSet::Ruby,
            Self::Cpan => UpdateSet::Cpan,
            Self::Pub => UpdateSet::Pub,
            Self::Composer => UpdateSet::Composer,
            Self::Cabal => UpdateSet::Cabal,
            Self::SwiftPm => UpdateSet::SwiftPm,
            Self::Opam => UpdateSet::Opam,
            Self::Hex => UpdateSet::Hex,
            Self::Julia => UpdateSet::Julia,
            Self::Npm => UpdateSet::Npm,
            Self::Uv | Self::Bazel => UpdateSet::Bazel,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Configured set.
pub struct ConfiguredSet {
    /// The kind field.
    pub kind: ConfiguredKind,
    /// The manifests field.
    pub manifests: Vec<String>,
    /// The name field.
    pub name: String,
    /// The repository field.
    pub repository: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Edit plan outcome.
pub enum EditPlanOutcome {
    /// The Changed variant.
    Changed(String),
    /// The Unchanged variant.
    Unchanged,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
/// Edit error.
pub enum EditError {
    #[error(
        "ambiguous requirement for {package:?} in {manifest}: {count} matches (nothing widened; widen one requirement per invocation)"
    )]
    /// The Ambiguous variant.
    Ambiguous {
        /// The manifest field.
        manifest: String,
        /// The package field.
        package: String,
        /// The count field.
        count: usize,
    },
    #[error(
        "update needs one package, not a whole set: {set:?} selects the set; use `{set}:<package> <version>`"
    )]
    /// The `BareSet` variant.
    BareSet {
        /// The set field.
        set: String,
    },
    #[error("empty update selector or version; expected `dx update <set:package> <version>`")]
    /// The Empty variant.
    Empty,
    #[error("{detail}")]
    /// The Hubs variant.
    Hubs {
        /// The detail field.
        detail: String,
    },
    #[error("invalid package {package:?} for set {set}: {reason}")]
    /// The `InvalidPackage` variant.
    InvalidPackage {
        /// The set field.
        set: &'static str,
        /// The package field.
        package: String,
        /// The reason field.
        reason: &'static str,
    },
    #[error(
        "github-actions {package:?} tag {tag:?} needs SHA resolution via the upstream GitHub releases client; pass the resolved SHA as <version> (nothing widened)"
    )]
    /// The `NeedsSha` variant.
    NeedsSha {
        /// The package field.
        package: String,
        /// The tag field.
        tag: String,
    },
    #[error("update needs `set:package`, not a label or path: {target:?}")]
    /// The `NotAPackage` variant.
    NotAPackage {
        /// The target field.
        target: String,
    },
    #[error("no declared requirement for {package:?} in {manifest} (nothing widened)")]
    /// The `NotFound` variant.
    NotFound {
        /// The manifest field.
        manifest: String,
        /// The package field.
        package: String,
    },
    #[error(
        "pins {package:?} needs its release downloaded before it can be rewritten (nothing widened)"
    )]
    /// The `PinsUnresolved` variant.
    PinsUnresolved {
        /// The package field.
        package: String,
    },
    #[error("unknown update selector {selector:?}; expected {} as `set:package` (e.g. bazel:rules_cc)", UpdateSet::builtin_names().join("|"))]
    /// The `UnknownSelector` variant.
    UnknownSelector {
        /// The selector field.
        selector: String,
    },
    #[error("unsupported manifest shape in {manifest}: {reason} (nothing widened)")]
    /// The `UnsupportedManifest` variant.
    UnsupportedManifest {
        /// The manifest field.
        manifest: String,
        /// The reason field.
        reason: String,
    },
    #[error(transparent)]
    /// The Version variant.
    Version(#[from] VersionError),
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Dep target.
pub struct DepTarget {
    /// The configured field.
    pub configured: Option<ConfiguredSet>,
    /// The manifest field.
    pub manifest: Option<String>,
    /// The package field.
    pub package: String,
    /// The set field.
    pub set: UpdateSet,
}

impl DepTarget {
    /// Follow up.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn follow_up(&self) -> Result<Option<String>, EditError> {
        let Some(set) = self.configured.as_ref() else {
            return Ok(None);
        };
        if set.kind != ConfiguredKind::Nuget {
            return Ok(None);
        }
        let dir = set
            .manifests
            .first()
            .and_then(|manifest| manifest.rsplit_once('/'))
            .map_or(".", |(dir, _)| dir);
        Ok(Some(format!(
            "{} is not re-resolved: run `paket update` in {dir}, then `dx update {}`",
            lock_hubs::state_of("nuget")?,
            set.name
        )))
    }

    #[must_use]
    /// Is configured bazel.
    #[inline]
    pub fn is_configured_bazel(&self) -> bool {
        matches!(self.configured.as_ref(), Some(set) if set.kind == ConfiguredKind::Bazel)
    }

    #[must_use]
    /// Is configured ruby.
    #[inline]
    pub fn is_configured_ruby(&self) -> bool {
        matches!(self.configured.as_ref(), Some(set) if set.kind == ConfiguredKind::Ruby)
    }
    #[must_use]
    /// Needs update refresh.
    #[inline]
    pub fn needs_update_refresh(&self) -> bool {
        self.configured.as_ref().map_or_else(
            || self.set.needs_update_refresh(),
            |set| set.kind != ConfiguredKind::Nuget,
        )
    }

    #[must_use]
    /// Refresh command.
    #[inline]
    pub fn refresh_command(&self) -> String {
        if self.is_configured_bazel() {
            "bazel mod deps".to_owned()
        } else if self.is_configured_ruby() {
            "bazel run @rules_dx//ruby/private/tools/lock".to_owned()
        } else {
            format!("dx update {}", self.refresh_selector())
        }
    }

    #[must_use]
    /// Refresh selector.
    #[inline]
    pub fn refresh_selector(&self) -> String {
        self.configured.as_ref().map_or_else(
            || refresh_selector(self.set, &self.package),
            |set| configured_refresh_selector(set, &self.package),
        )
    }

    #[must_use]
    /// Target manifest.
    #[inline]
    pub fn target_manifest(&self) -> &str {
        target_manifest(self.set, &self.package, self.manifest.as_deref())
    }
}

impl UpdateRequest {
    #[must_use]
    /// The package the request updates.
    #[inline]
    pub fn package(&self) -> &str {
        &self.package
    }

    #[must_use]
    /// The version text as the user wrote it.
    #[inline]
    pub fn raw_version(&self) -> &str {
        &self.raw_version
    }

    #[must_use]
    /// The selector the request came from.
    #[inline]
    pub fn selector(&self) -> &str {
        &self.selector
    }

    #[must_use]
    /// The update set the package belongs to.
    #[inline]
    pub const fn set(&self) -> UpdateSet {
        self.set
    }

    #[must_use]
    /// The version to widen to.
    #[inline]
    pub const fn version(&self) -> &WidenVersion {
        &self.version
    }

    #[must_use]
    /// Configured manifests.
    #[inline]
    pub fn configured_manifests(&self) -> Option<&[String]> {
        self.configured.as_ref().map(|set| set.manifests.as_slice())
    }

    #[must_use]
    /// Configured name.
    #[inline]
    pub fn configured_name(&self) -> Option<&str> {
        self.configured.as_ref().map(|set| set.name.as_str())
    }

    #[must_use]
    /// For target.
    #[inline]
    pub fn for_target(
        target: &DepTarget,
        version: WidenVersion,
        selector: &str,
        raw_version: &str,
    ) -> Self {
        Self {
            configured: target.configured.clone(),
            manifest: target.manifest.clone(),
            package: target.package.clone(),
            raw_version: raw_version.to_owned(),
            resolved_pins: None,
            resolved_tag: None,
            selector: selector.to_owned(),
            set: target.set,
            version,
        }
    }

    #[must_use]
    /// Needs update refresh.
    #[inline]
    pub fn needs_update_refresh(&self) -> bool {
        self.target().needs_update_refresh()
    }
    /// Parse.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn parse(selector: &str, version: &str) -> Result<Self, EditError> {
        let head = selector.split_once(':').map_or(selector, |(head, _)| head);
        if !selector.is_empty() && !UpdateSet::builtin_names().contains(&head) {
            return Err(EditError::UnknownSelector {
                selector: selector.to_owned(),
            });
        }
        Self::parse_grammar(selector, version)
    }

    #[cfg(test)]
    /// Parse configured.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn parse_configured(
        set_name: &str,
        manifest: &str,
        selector: &str,
        version: &str,
    ) -> Result<Self, EditError> {
        Self::parse_configured_as(ConfiguredKind::Bazel, set_name, manifest, selector, version)
    }

    /// Parse configured as.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn parse_configured_as(
        kind: ConfiguredKind,
        set_name: &str,
        manifest: &str,
        selector: &str,
        version: &str,
    ) -> Result<Self, EditError> {
        Self::parse_configured_set(
            kind,
            set_name,
            &[manifest.to_owned()],
            None,
            selector,
            version,
        )
    }

    /// Parse configured set.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn parse_configured_set(
        kind: ConfiguredKind,
        set_name: &str,
        manifests: &[String],
        repository: Option<&str>,
        selector: &str,
        version: &str,
    ) -> Result<Self, EditError> {
        if selector.is_empty() || version.is_empty() {
            return Err(EditError::Empty);
        }
        let package = match kind {
            ConfiguredKind::Bazel => parse_configured_selector(set_name, selector)?,
            ConfiguredKind::Npm
            | ConfiguredKind::Uv
            | ConfiguredKind::Cargo
            | ConfiguredKind::Maven
            | ConfiguredKind::Nuget
            | ConfiguredKind::Go
            | ConfiguredKind::Ruby
            | ConfiguredKind::Cpan
            | ConfiguredKind::Pub
            | ConfiguredKind::Cabal
            | ConfiguredKind::Composer
            | ConfiguredKind::SwiftPm
            | ConfiguredKind::Opam
            | ConfiguredKind::Hex
            | ConfiguredKind::Julia => parse_foreign_selector(set_name, kind, selector)?,
        };
        let set = kind.grammar();
        let parsed = version::parse(set, version)?;
        Ok(Self {
            configured: Some(ConfiguredSet {
                kind,
                manifests: manifests.to_vec(),
                name: set_name.to_owned(),
                repository: repository.map(str::to_owned),
            }),
            manifest: manifests.first().cloned(),
            package,
            raw_version: version.to_owned(),
            resolved_pins: None,
            resolved_tag: None,
            selector: selector.to_owned(),
            set,
            version: parsed,
        })
    }

    pub(crate) fn parse_grammar(selector: &str, version: &str) -> Result<Self, EditError> {
        if selector.is_empty() || version.is_empty() {
            return Err(EditError::Empty);
        }
        let (set, package) = parse_selector(selector)?;
        let parsed = version::parse(set, version)?;
        Ok(Self {
            configured: None,
            manifest: None,
            package,
            raw_version: version.to_owned(),
            resolved_pins: None,
            resolved_tag: None,
            selector: selector.to_owned(),
            set,
            version: parsed,
        })
    }

    /// Plan edit.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn plan_edit(&self, content: &str) -> Result<String, EditError> {
        self.plan_edit_in(self.target_manifest(), content)
    }

    /// Plan edit in.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn plan_edit_in(&self, manifest: &str, content: &str) -> Result<String, EditError> {
        if matches!(self.configured.as_ref(), Some(set) if set.kind == ConfiguredKind::Uv) {
            return plan_pyproject_toml(content, &self.package, &self.version);
        }
        match self.set {
            UpdateSet::Bazel => {
                if self.package == ".bazelversion" {
                    plan_bazelversion(content, &self.version)
                } else {
                    plan_module_bazel(content, &self.package, &self.version)
                }
            }
            UpdateSet::Containers => plan_oci_pull(content, &self.package, &self.version),
            UpdateSet::Pins => {
                self.resolved_pins
                    .clone()
                    .ok_or_else(|| EditError::PinsUnresolved {
                        package: self.package.clone(),
                    })
            }
            UpdateSet::Cargo => plan_cargo_toml(manifest, content, &self.package, &self.version),
            UpdateSet::Npm => plan_package_json(content, &self.package, &self.version),
            UpdateSet::Go => plan_go_mod(manifest, content, &self.package, &self.version),
            UpdateSet::Maven => plan_maven_module_bazel(
                manifest,
                content,
                &self.package,
                &self.version,
                self.configured
                    .as_ref()
                    .and_then(|set| set.repository.as_deref()),
            ),
            UpdateSet::NuGet => {
                plan_paket_dependencies(manifest, content, &self.package, &self.version)
            }
            UpdateSet::Ruby => plan_gemfile(manifest, content, &self.package, &self.version),
            UpdateSet::Cpan => plan_cpanfile(manifest, content, &self.package, &self.version),
            UpdateSet::Pub => plan_pubspec(manifest, content, &self.package, &self.version),
            UpdateSet::Cabal => plan_cabal(manifest, content, &self.package, &self.version),
            UpdateSet::Hex => plan_mix_exs(manifest, content, &self.package, &self.version),
            UpdateSet::Julia => plan_julia_project(manifest, content, &self.package, &self.version),
            UpdateSet::Composer => {
                plan_composer_json(manifest, content, &self.package, &self.version)
            }
            UpdateSet::SwiftPm => {
                plan_package_swift(manifest, content, &self.package, &self.version)
            }
            UpdateSet::Opam => plan_opam(manifest, content, &self.package, &self.version),
            UpdateSet::GithubActions => plan_github_workflow(
                content,
                &self.package,
                &self.version,
                self.resolved_tag.as_deref(),
            ),
        }
    }

    /// Plan edit outcome.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn plan_edit_outcome(
        &self,
        manifest: &str,
        content: &str,
    ) -> Result<EditPlanOutcome, EditError> {
        let widened = self.plan_edit_in(manifest, content)?;
        if widened == content {
            Ok(EditPlanOutcome::Unchanged)
        } else {
            Ok(EditPlanOutcome::Changed(widened))
        }
    }

    #[must_use]
    /// Refresh selector.
    #[inline]
    pub fn refresh_selector(&self) -> String {
        self.target().refresh_selector()
    }

    /// Summary.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn summary(&self) -> Result<String, EditError> {
        let through = self.target().follow_up()?.unwrap_or_else(|| {
            if self.needs_update_refresh() {
                format!(
                    "then refresh via `{}` automatically",
                    self.target().refresh_command()
                )
            } else {
                "then preset flag-diff review plus `bazel build //...`".to_owned()
            }
        });
        let place = self
            .configured
            .as_ref()
            .filter(|set| set.kind == ConfiguredKind::Cargo)
            .map_or_else(
                || {
                    if self.set == UpdateSet::Cargo && self.manifest.is_none() {
                        "every manifest of the crate.from_cargo hub in MODULE.bazel".to_owned()
                    } else {
                        self.target_manifest().to_owned()
                    }
                },
                |set| format!("every manifest of set {} that declares the crate", set.name),
            );
        Ok(format!(
            "Widen {} to {} in {place} ({through})",
            self.selector,
            self.version.display(),
        ))
    }

    #[must_use]
    /// Target.
    #[inline]
    pub fn target(&self) -> DepTarget {
        DepTarget {
            configured: self.configured.clone(),
            manifest: self.manifest.clone(),
            package: self.package.clone(),
            set: self.set,
        }
    }

    #[must_use]
    /// Target manifest.
    #[inline]
    pub fn target_manifest(&self) -> &str {
        target_manifest(self.set, &self.package, self.manifest.as_deref())
    }

    #[must_use]
    /// With resolved pins.
    #[inline]
    pub fn with_resolved_pins(&self, text: String) -> Self {
        Self {
            resolved_pins: Some(text),
            ..self.clone()
        }
    }

    /// With resolved sha.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn with_resolved_sha(&self, sha: &str) -> Result<Self, EditError> {
        let WidenVersion::GitTag(ref tag) = self.version else {
            return Err(EditError::Empty);
        };
        let mut resolved = Self::parse(&self.selector, sha)?;
        resolved.resolved_tag = Some(tag.clone());
        Ok(resolved)
    }
}

impl EditError {
    pub(crate) fn unsupported_manifest(hub: &str, reason: impl Into<String>) -> Self {
        match lock_hubs::manifest_of(hub) {
            Ok(manifest) => Self::UnsupportedManifest {
                manifest: manifest.to_owned(),
                reason: reason.into(),
            },
            Err(error) => error.into(),
        }
    }
}

impl From<dx_adopt::AdoptError> for EditError {
    #[inline]
    fn from(error: dx_adopt::AdoptError) -> Self {
        Self::Hubs {
            detail: error.to_string(),
        }
    }
}

fn configured_refresh_selector(set: &ConfiguredSet, package: &str) -> String {
    match set.kind {
        ConfiguredKind::Npm => format!("{}:{package}", set.name),
        ConfiguredKind::Uv
        | ConfiguredKind::Bazel
        | ConfiguredKind::Cargo
        | ConfiguredKind::Maven
        | ConfiguredKind::Nuget
        | ConfiguredKind::Cabal
        | ConfiguredKind::Go => set.name.clone(),
        ConfiguredKind::Ruby
        | ConfiguredKind::Cpan
        | ConfiguredKind::Pub
        | ConfiguredKind::Composer
        | ConfiguredKind::SwiftPm
        | ConfiguredKind::Opam
        | ConfiguredKind::Hex
        | ConfiguredKind::Julia => {
            format!("{}:{package}", set.name)
        }
    }
}

fn refresh_selector(set: UpdateSet, package: &str) -> String {
    match set {
        UpdateSet::Npm => format!("{}:{}", set.name(), package),
        UpdateSet::Bazel | UpdateSet::Containers | UpdateSet::GithubActions | UpdateSet::Pins => {
            String::new()
        }
        UpdateSet::Cabal
        | UpdateSet::Cargo
        | UpdateSet::Composer
        | UpdateSet::Cpan
        | UpdateSet::Go
        | UpdateSet::Hex
        | UpdateSet::Julia
        | UpdateSet::Maven
        | UpdateSet::NuGet
        | UpdateSet::Opam
        | UpdateSet::Pub
        | UpdateSet::Ruby
        | UpdateSet::SwiftPm => set.name().to_owned(),
    }
}

fn target_manifest<'a>(set: UpdateSet, package: &'a str, manifest: Option<&'a str>) -> &'a str {
    if let Some(present) = manifest {
        return present;
    }
    match set {
        UpdateSet::Bazel => {
            if package == ".bazelversion" {
                ".bazelversion"
            } else {
                "MODULE.bazel"
            }
        }
        UpdateSet::GithubActions => WORKFLOW_DIR,
        UpdateSet::Containers => "MODULE.bazel",
        UpdateSet::Pins => pins::split(package).0,
        UpdateSet::Cargo
        | UpdateSet::Go
        | UpdateSet::Maven
        | UpdateSet::Npm
        | UpdateSet::NuGet
        | UpdateSet::Cpan
        | UpdateSet::Opam
        | UpdateSet::Pub
        | UpdateSet::Cabal
        | UpdateSet::SwiftPm
        | UpdateSet::Hex
        | UpdateSet::Julia
        | UpdateSet::Ruby
        | UpdateSet::Composer => "",
    }
}

/// Parse selector.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse_selector(selector: &str) -> Result<(UpdateSet, String), EditError> {
    if selector.is_empty() {
        return Err(EditError::Empty);
    }
    if is_target_shape(selector)? {
        return Err(EditError::NotAPackage {
            target: selector.to_owned(),
        });
    }
    if let Some(set) = UpdateSet::parse(selector) {
        return Err(EditError::BareSet {
            set: set.name().to_owned(),
        });
    }
    let Some((head, tail)) = selector.split_once(':') else {
        return Err(EditError::UnknownSelector {
            selector: selector.to_owned(),
        });
    };
    let Some(set) = UpdateSet::parse(head) else {
        return Err(EditError::UnknownSelector {
            selector: selector.to_owned(),
        });
    };
    if tail.is_empty() {
        return Err(EditError::InvalidPackage {
            set: set.name(),
            package: tail.to_owned(),
            reason: "package identity is empty",
        });
    }
    if set != UpdateSet::Maven && tail.contains(':') {
        return Err(EditError::InvalidPackage {
            set: set.name(),
            package: tail.to_owned(),
            reason: "package identity never contains ':'",
        });
    }
    validate_package(set, tail)?;
    Ok((set, tail.to_owned()))
}

/// Parse configured selector.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse_configured_selector(set_name: &str, selector: &str) -> Result<String, EditError> {
    if selector.is_empty() {
        return Err(EditError::Empty);
    }
    let Some((_, tail)) = selector.split_once(':') else {
        return Err(EditError::BareSet {
            set: set_name.to_owned(),
        });
    };
    let invalid = |reason: &'static str| EditError::InvalidPackage {
        set: UpdateSet::Bazel.name(),
        package: tail.to_owned(),
        reason,
    };
    if tail.is_empty() {
        return Err(invalid("package identity is empty"));
    }
    if tail.contains(':') {
        return Err(invalid("package identity never contains ':'"));
    }
    if tail == ".bazelversion" {
        return Err(invalid(
            "configured bazel sets widen MODULE.bazel bazel_dep pins only",
        ));
    }
    validate_package(UpdateSet::Bazel, tail)?;
    Ok(tail.to_owned())
}

pub(crate) fn parse_foreign_selector(
    set_name: &str,
    kind: ConfiguredKind,
    selector: &str,
) -> Result<String, EditError> {
    let Some((_, tail)) = selector.split_once(':') else {
        return Err(EditError::BareSet {
            set: set_name.to_owned(),
        });
    };
    let set = kind.grammar();
    if tail.is_empty() {
        return Err(EditError::InvalidPackage {
            set: set.name(),
            package: tail.to_owned(),
            reason: "package identity is empty",
        });
    }
    if kind == ConfiguredKind::Uv {
        let valid = tail
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
            && tail.starts_with(|ch: char| ch.is_ascii_alphanumeric());
        if !valid {
            return Err(EditError::InvalidPackage {
                set: "uv",
                package: tail.to_owned(),
                reason: "python package names use letters, digits, '-', '_' and '.'",
            });
        }
    } else {
        validate_package(set, tail)?;
    }
    Ok(tail.to_owned())
}

#[cfg(test)]
#[path = "request_tests.rs"]
mod tests;
