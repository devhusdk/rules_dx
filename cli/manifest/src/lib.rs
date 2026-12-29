extern crate alloc;

mod cabal;
mod cargo;
mod composer_json;
mod go_mod;
mod json;
mod julia_project;
mod list;
mod opam;
mod package_json;
mod packages_props;
mod pubspec;
mod pyproject;
#[cfg(test)]
mod tests;
mod version_catalog;

pub use cabal::Cabal;
pub use cargo::CargoToml;
pub use composer_json::ComposerJson;
pub use go_mod::GoMod;
pub use json::JsonScan;
pub use julia_project::JuliaProject;
pub use list::like_original;
pub use opam::Opam;
pub use package_json::PackageJson;
pub use packages_props::PackagesProps;
pub use pubspec::Pubspec;
pub use pyproject::Pyproject;
pub use version_catalog::{
    CatalogBundle, CatalogLibrary, VersionCatalog, amend_catalog, catalog_words, is_catalog_alias,
    long_catalog_alias,
};

pub const DEV: &str = "dev";
pub const NORMAL: &str = "";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Manifest {
    pub dependencies: Vec<Dependency>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dependency {
    pub group: String,
    pub line: usize,
    pub name: String,
    pub options: Vec<String>,
    pub requirement: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct New<'a> {
    pub group: &'a str,
    pub id: &'a str,
    pub name: &'a str,
    pub requirement: &'a str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error {
    pub line: Option<usize>,
    pub message: String,
}

impl Error {
    #[inline]
    #[must_use]
    pub fn at(line: usize, message: impl Into<String>) -> Self {
        Self {
            line: Some(line),
            message: message.into(),
        }
    }

    #[inline]
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            line: None,
            message: message.into(),
        }
    }

    #[inline]
    #[must_use]
    pub fn absent(name: &str) -> Self {
        Self::new(format!("{name:?} is not in the manifest"))
    }
}

impl core::fmt::Display for Error {
    #[inline]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if let Some(line) = self.line {
            write!(f, "line {line}: ")?;
        }
        f.write_str(&self.message)
    }
}

impl core::error::Error for Error {}

#[inline]
#[must_use]
pub fn keep_operator(requirement: &str, version: &str) -> Option<String> {
    let number = requirement.trim_start_matches(['^', '~', '>', '<', '=', ' ']);
    let operator = requirement
        .strip_suffix(number)
        .filter(|operator| !matches!(operator.trim(), "<" | ">"))?;
    let digits = number.strip_prefix('v').unwrap_or(number);
    let single = digits.starts_with(|ch: char| ch.is_ascii_digit()) && !digits.contains([' ', ',']);
    single.then(|| format!("{operator}{version}"))
}

pub(crate) fn keep_one_of(operators: &[&str], requirement: &str, version: &str) -> Option<String> {
    let number = requirement.trim_start_matches(['^', '~', '>', '<', '=', ' ']);
    let operator = requirement.strip_suffix(number)?.trim_end();
    let is_version = number.split(['.', '-', '+', '!', '_']).all(|part| {
        part.chars().all(|ch| ch.is_ascii_alphanumeric()) && !matches!(part, "x" | "X")
    });
    keep_operator(requirement, version).filter(|_| is_version && operators.contains(&operator))
}

pub trait Format: Sync {
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error>;

    #[inline]
    fn is_set_elsewhere(&self, _requirement: &str) -> bool {
        false
    }

    fn moved(&self, requirement: &str, version: &str) -> Option<String>;

    fn read(&self, text: &str) -> Result<Manifest, Error>;

    fn remove(&self, text: &str, name: &str) -> Result<String, Error>;

    #[inline]
    fn requirement(&self, version: &str) -> String {
        version.to_owned()
    }

    #[inline]
    fn same_name(&self, left: &str, right: &str) -> bool {
        left == right
    }

    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error>;

    #[inline]
    fn declares(&self, text: &str, name: &str) -> Result<bool, Error> {
        Ok(self
            .read(text)?
            .dependencies
            .iter()
            .any(|dependency| self.same_name(&dependency.name, name)))
    }
}
