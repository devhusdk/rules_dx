#[path = "add_plans.rs"]
mod plans;

use super::request::{ConfiguredKind, DepTarget, EditError, UpdateRequest};
use super::sets::UpdateSet;
use super::version::WidenVersion;
use dx_gomod::GoEditError;
use dx_module_bazel::ModuleFile;

const GITHUB_ACTIONS_HINT: &str = "add the `uses:` step to the workflow, then pin it with `dx update github-actions:<owner/repo> <tag-or-sha>`";

#[derive(Clone, Debug, Eq, PartialEq)]
/// Add request.
pub struct AddRequest {
    /// The `raw_version` field.
    pub raw_version: String,
    /// The selector field.
    pub selector: String,
    /// The target field.
    pub target: DepTarget,
    /// The version field.
    pub version: WidenVersion,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
/// Add error.
pub enum AddError {
    #[error(
        "{selector} is already declared in {manifest}; use `dx update {selector} <version>` to change its version (nothing added)"
    )]
    /// The Declared variant.
    Declared {
        /// The manifest field.
        manifest: String,
        /// The selector field.
        selector: String,
    },
    #[error("unsupported manifest shape in {manifest}: {reason} (nothing added)")]
    /// The `UnsupportedManifest` variant.
    UnsupportedManifest {
        /// The manifest field.
        manifest: String,
        /// The reason field.
        reason: String,
    },
    #[error("add does not support {selector:?}: {hint}")]
    /// The `UnsupportedSet` variant.
    UnsupportedSet {
        /// The hint field.
        hint: &'static str,
        /// The selector field.
        selector: String,
    },
    #[error(transparent)]
    /// The Update variant.
    Update(EditError),
}

impl From<EditError> for AddError {
    #[inline]
    fn from(error: EditError) -> Self {
        match error {
            EditError::UnsupportedManifest { manifest, reason } => {
                Self::UnsupportedManifest { manifest, reason }
            }
            other @ (EditError::Hubs { .. }
            | EditError::Empty
            | EditError::UnknownSelector { .. }
            | EditError::InvalidPackage { .. }
            | EditError::BareSet { .. }
            | EditError::NotAPackage { .. }
            | EditError::NotFound { .. }
            | EditError::Ambiguous { .. }
            | EditError::NeedsSha { .. }
            | EditError::PinsUnresolved { .. }
            | EditError::Version(_)) => Self::Update(other),
        }
    }
}

impl AddRequest {
    #[must_use]
    /// As request.
    #[inline]
    pub fn as_request(&self) -> UpdateRequest {
        UpdateRequest::for_target(
            &self.target,
            self.version.clone(),
            &self.selector,
            &self.raw_version,
        )
    }

    fn exact_version(&self) -> Result<String, AddError> {
        match self.version {
            WidenVersion::Semver(ref version) => Ok(version.to_string()),
            WidenVersion::GitTag(_)
            | WidenVersion::GitCommit(_)
            | WidenVersion::Gem(_)
            | WidenVersion::Cpan(_)
            | WidenVersion::Opam(_)
            | WidenVersion::Release(_)
            | WidenVersion::Digest(_) => {
                Err(self.unsupported("expected exact semver".to_owned()))
            }
        }
    }

    #[must_use]
    /// From request.
    #[inline]
    pub fn from_request(request: &UpdateRequest) -> Self {
        Self {
            raw_version: request.raw_version.clone(),
            selector: request.selector.clone(),
            target: request.target(),
            version: request.version.clone(),
        }
    }

    fn insert_into_set(&self, content: &str, version: &str) -> Result<String, AddError> {
        let package = self.package();
        match self.set() {
            UpdateSet::Bazel => ModuleFile::parse(content)
                .and_then(|module| module.insert_bazel_dep(package, version))
                .map_err(|error| self.unsupported(error.to_string())),
            UpdateSet::Maven => ModuleFile::parse(content)
                .and_then(|module| {
                    let coordinate = format!("{package}:{version}");
                    self.target
                        .configured
                        .as_ref()
                        .and_then(|cand| cand.repository.as_deref())
                        .map_or_else(
                            || module.insert_maven_artifact(&coordinate),
                            |repository| module.insert_maven_artifact_in(repository, &coordinate),
                        )
                })
                .map_err(|error| self.unsupported(error.to_string())),
            UpdateSet::Go => dx_gomod::insert_require(content, package, &format!("v{version}"))
                .map_err(|error| match error {
                    GoEditError::Invalid(reason) => self.unsupported(reason),
                    other @ (GoEditError::NotFound | GoEditError::Ambiguous(_)) => {
                        self.unsupported(format!("{other:?}"))
                    }
                }),
            UpdateSet::Cargo => plans::insert_cargo_dependency(content, package, version)
                .map_err(|error| self.unsupported(error.to_string())),
            UpdateSet::Npm => plans::insert_npm_dependency(content, package, version)
                .map_err(|error| self.unsupported(error.to_string())),
            UpdateSet::NuGet => plans::insert_paket_dependency(content, package, version)
                .map_err(|error| self.unsupported(error.to_string())),
            UpdateSet::GithubActions => Err(AddError::UnsupportedSet {
                hint: GITHUB_ACTIONS_HINT,
                selector: self.selector.clone(),
            }),
            UpdateSet::Pins => Err(AddError::UnsupportedSet {
                hint: "list the pins.json in the lang.json pins entry",
                selector: self.selector.clone(),
            }),
            UpdateSet::Containers => Err(AddError::UnsupportedSet {
                hint: "add an oci.pull to MODULE.bazel",
                selector: self.selector.clone(),
            }),
            UpdateSet::Composer => Err(AddError::UnsupportedSet {
                hint: "edit the composer manifest and run `composer update`",
                selector: self.selector.clone(),
            }),
            UpdateSet::SwiftPm => Err(AddError::UnsupportedSet {
                hint: "edit the swiftpm manifest and run `swift package resolve`",
                selector: self.selector.clone(),
            }),
            UpdateSet::Pub => Err(AddError::UnsupportedSet {
                hint: "edit the pub manifest and run `dart pub get`",
                selector: self.selector.clone(),
            }),
            UpdateSet::Cabal => Err(AddError::UnsupportedSet {
                hint: "edit the .cabal file and run the cabal lock step",
                selector: self.selector.clone(),
            }),
            UpdateSet::Opam => Err(AddError::UnsupportedSet {
                hint: "edit the .opam file and run `opam lock`",
                selector: self.selector.clone(),
            }),
            UpdateSet::Hex => Err(AddError::UnsupportedSet {
                hint: "edit the hex manifest and run `mix deps.get`",
                selector: self.selector.clone(),
            }),
            UpdateSet::Julia => Err(AddError::UnsupportedSet {
                hint: "edit the julia manifest and run `julia -e 'using Pkg; Pkg.add(\"Name\")'`",
                selector: self.selector.clone(),
            }),
            UpdateSet::Cpan => Err(AddError::UnsupportedSet {
                hint: "edit the cpan manifest and run `carton install`",
                selector: self.selector.clone(),
            }),
            UpdateSet::Ruby => Err(AddError::UnsupportedSet {
                hint: "edit the ruby manifest and run `dx update --apply <set>`",
                selector: self.selector.clone(),
            }),
        }
    }

    #[must_use]
    /// Needs update refresh.
    #[inline]
    pub fn needs_update_refresh(&self) -> bool {
        self.target.needs_update_refresh()
    }

    #[must_use]
    /// Package.
    #[inline]
    pub fn package(&self) -> &str {
        &self.target.package
    }

    /// Plan insert.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn plan_insert(&self, content: &str) -> Result<String, AddError> {
        match self.as_request().plan_edit(content) {
            Ok(_) | Err(EditError::Ambiguous { .. }) => {
                return Err(AddError::Declared {
                    manifest: self.target_manifest().to_owned(),
                    selector: self.selector.clone(),
                });
            }
            Err(EditError::NotFound { .. }) => {}
            Err(other) => return Err(other.into()),
        }
        let package = self.package();
        if self.set() == UpdateSet::Ruby {
            return plans::insert_gem(content, package, &self.version.display())
                .map_err(|error| self.unsupported(error.to_string()));
        }
        let version = self.exact_version()?;
        if self.target.configured.as_ref().map(|set| set.kind) == Some(ConfiguredKind::Uv) {
            return plans::insert_pyproject_dependency(content, package, &version)
                .map_err(|error| self.unsupported(error.to_string()));
        }
        self.insert_into_set(content, &version)
    }

    #[must_use]
    /// Refresh selector.
    #[inline]
    pub fn refresh_selector(&self) -> String {
        self.target.refresh_selector()
    }

    #[must_use]
    /// Set.
    #[inline]
    pub const fn set(&self) -> UpdateSet {
        self.target.set
    }

    #[must_use]
    /// Target manifest.
    #[inline]
    pub fn target_manifest(&self) -> &str {
        self.target.target_manifest()
    }

    fn unsupported(&self, reason: String) -> AddError {
        AddError::UnsupportedManifest {
            manifest: self.target_manifest().to_owned(),
            reason,
        }
    }
}

#[cfg(test)]
#[path = "add_tests.rs"]
mod tests;
