use super::request::{ConfiguredKind, DepTarget, EditError, UpdateRequest};
use super::sets::UpdateSet;
use super::version::WidenVersion;

#[derive(Clone, Debug, Eq, PartialEq)]
/// Add request.
pub struct AddRequest {
    /// The target.
    pub target: DepTarget,
    /// The version.
    pub version: WidenVersion,
    /// The selector.
    pub selector: String,
    /// The raw version.
    pub raw_version: String,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
/// Add error.
pub enum AddError {
    #[error("add does not support {selector:?}: {hint}")]
    /// Unsupported set.
    UnsupportedSet {
        /// The selector.
        selector: String,
        /// The hint.
        hint: &'static str,
    },
    #[error(
        "{selector} is already declared in {manifest}; use `dx update {selector} <version>` to change its version (nothing added)"
    )]
    /// Declared.
    Declared {
        /// The selector.
        selector: String,
        /// The manifest.
        manifest: String,
    },
    #[error("unsupported manifest shape in {manifest}: {reason} (nothing added)")]
    /// Unsupported manifest.
    UnsupportedManifest {
        /// The manifest.
        manifest: String,
        /// The reason.
        reason: String,
    },
    #[error(transparent)]
    /// Update.
    Update(EditError),
}

impl From<EditError> for AddError {
    #[inline]
    fn from(error: EditError) -> Self {
        match error {
            EditError::UnsupportedManifest { manifest, reason } => {
                Self::UnsupportedManifest { manifest, reason }
            }
            other @ (EditError::Hubs { detail: _ }
            | EditError::Empty
            | EditError::UnknownSelector { selector: _ }
            | EditError::InvalidPackage {
                set: _,
                package: _,
                reason: _,
            }
            | EditError::BareSet { set: _ }
            | EditError::NotAPackage { target: _ }
            | EditError::NotFound {
                manifest: _,
                package: _,
            }
            | EditError::Ambiguous {
                manifest: _,
                package: _,
                count: _,
            }
            | EditError::NeedsSha { package: _, tag: _ }
            | EditError::PinsUnresolved { package: _ }
            | EditError::Version(_)) => Self::Update(other),
        }
    }
}

const GITHUB_ACTIONS_HINT: &str = "add the `uses:` step to the workflow, then pin it with `dx update github-actions:<owner/repo> <tag-or-sha>`";

impl AddRequest {
    #[must_use]
    /// From request.
    #[inline]
    pub fn from_request(request: &UpdateRequest) -> Self {
        Self {
            target: request.target(),
            version: request.version.clone(),
            selector: request.selector.clone(),
            raw_version: request.raw_version.clone(),
        }
    }

    #[must_use]
    /// Set.
    #[inline]
    pub const fn set(&self) -> UpdateSet {
        self.target.set
    }

    #[must_use]
    /// Package.
    #[inline]
    pub fn package(&self) -> &str {
        &self.target.package
    }

    #[must_use]
    /// Needs update refresh.
    #[inline]
    pub fn needs_update_refresh(&self) -> bool {
        self.target.needs_update_refresh()
    }

    #[must_use]
    /// Refresh selector.
    #[inline]
    pub fn refresh_selector(&self) -> String {
        self.target.refresh_selector()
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

    /// Plan insert.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn plan_insert(&self, content: &str) -> Result<String, AddError> {
        match self.as_request().plan_edit(content) {
            Ok(_)
            | Err(EditError::Ambiguous {
                manifest: _,
                package: _,
                count: _,
            }) => {
                return Err(AddError::Declared {
                    selector: self.selector.clone(),
                    manifest: self.target_manifest().to_owned(),
                });
            }
            Err(EditError::NotFound {
                manifest: _,
                package: _,
            }) => {}
            Err(other) => return Err(other.into()),
        }
        let package = self.package();
        if self.set() == UpdateSet::Ruby {
            return plans::insert_gem(content, package, &self.version.display())
                .map_err(|error| self.unsupported(error.to_string()));
        }
        let version = match self.version {
            WidenVersion::Semver(ref version) => version.to_string(),
            WidenVersion::GitTag(_)
            | WidenVersion::GitCommit(_)
            | WidenVersion::Gem(_)
            | WidenVersion::Cpan(_)
            | WidenVersion::Opam(_)
            | WidenVersion::Release(_)
            | WidenVersion::Digest(_) => {
                return Err(self.unsupported("expected exact semver".to_owned()));
            }
        };
        if self.target.configured.as_ref().map(|set| set.kind) == Some(ConfiguredKind::Uv) {
            return plans::insert_pyproject_dependency(content, package, &version)
                .map_err(|error| self.unsupported(error.to_string()));
        }
        self.insert_for_set(content, package, &version)
    }

    fn insert_for_set(
        &self,
        content: &str,
        package: &str,
        version: &str,
    ) -> Result<String, AddError> {
        match self.set() {
            UpdateSet::Bazel => dx_module_bazel::ModuleFile::parse(content)
                .and_then(|module| module.insert_bazel_dep(package, &version))
                .map_err(|error| self.unsupported(error.to_string())),
            UpdateSet::Maven => dx_module_bazel::ModuleFile::parse(content)
                .and_then(|module| {
                    let coordinate = format!("{package}:{version}");
                    self.target
                        .configured
                        .as_ref()
                        .and_then(|configured| configured.repository.as_deref())
                        .map_or_else(
                            || module.insert_maven_artifact(&coordinate),
                            |repository| module.insert_maven_artifact_in(repository, &coordinate),
                        )
                })
                .map_err(|error| self.unsupported(error.to_string())),
            UpdateSet::Go => dx_gomod::insert_require(content, package, &format!("v{version}"))
                .map_err(|error| match error {
                    dx_gomod::GoEditError::Invalid(reason) => self.unsupported(reason),
                    other @ (dx_gomod::GoEditError::NotFound
                    | dx_gomod::GoEditError::Ambiguous(_)) => self.unsupported(format!("{other:?}")),
                }),
            UpdateSet::Cargo => plans::insert_cargo_dependency(content, package, &version)
                .map_err(|error| self.unsupported(error.to_string())),
            UpdateSet::Npm => plans::insert_npm_dependency(content, package, &version)
                .map_err(|error| self.unsupported(error.to_string())),
            UpdateSet::NuGet => plans::insert_paket_dependency(content, package, &version)
                .map_err(|error| self.unsupported(error.to_string())),
            UpdateSet::GithubActions => Err(AddError::UnsupportedSet {
                selector: self.selector.clone(),
                hint: GITHUB_ACTIONS_HINT,
            }),
            UpdateSet::Pins => Err(AddError::UnsupportedSet {
                selector: self.selector.clone(),
                hint: "list the pins.json in the lang.json pins entry",
            }),
            UpdateSet::Containers => Err(AddError::UnsupportedSet {
                selector: self.selector.clone(),
                hint: "add an oci.pull to MODULE.bazel",
            }),
            UpdateSet::Composer => Err(AddError::UnsupportedSet {
                selector: self.selector.clone(),
                hint: "edit the composer manifest and run `composer update`",
            }),
            UpdateSet::SwiftPm => Err(AddError::UnsupportedSet {
                selector: self.selector.clone(),
                hint: "edit the swiftpm manifest and run `swift package resolve`",
            }),
            UpdateSet::Pub => Err(AddError::UnsupportedSet {
                selector: self.selector.clone(),
                hint: "edit the pub manifest and run `dart pub get`",
            }),
            UpdateSet::Cabal => Err(AddError::UnsupportedSet {
                selector: self.selector.clone(),
                hint: "edit the .cabal file and run the cabal lock step",
            }),
            UpdateSet::Opam => Err(AddError::UnsupportedSet {
                selector: self.selector.clone(),
                hint: "edit the .opam file and run `opam lock`",
            }),
            UpdateSet::Hex => Err(AddError::UnsupportedSet {
                selector: self.selector.clone(),
                hint: "edit the hex manifest and run `mix deps.get`",
            }),
            UpdateSet::Julia => Err(AddError::UnsupportedSet {
                selector: self.selector.clone(),
                hint: "edit the julia manifest and run `julia -e 'using Pkg; Pkg.add(\"Name\")'`",
            }),
            UpdateSet::Cpan => Err(AddError::UnsupportedSet {
                selector: self.selector.clone(),
                hint: "edit the cpan manifest and run `carton install`",
            }),
            UpdateSet::Ruby => Err(AddError::UnsupportedSet {
                selector: self.selector.clone(),
                hint: "edit the ruby manifest and run `dx update --apply <set>`",
            }),
        }
    }
}

#[path = "add_plans.rs"]
mod plans;

#[cfg(test)]
#[path = "add_tests.rs"]
mod tests;
