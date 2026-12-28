pub mod bcr;
pub mod cabal;
pub mod cargo;
pub mod composer;
pub mod containers;
pub mod cpan;
pub mod dub;
pub mod github;
pub mod go;
pub mod hex;
pub mod julia;
pub mod locked;
pub mod luarocks;
pub mod maven;
pub mod npm;
pub mod nuget;
pub mod opam;
pub mod pub_dev;
pub mod pypi;
pub mod ruby;
pub mod swiftpm;

use alloc::collections::BTreeMap;
use core::cmp::Ordering;
use dx_ecosystems::pep503_name;
use dx_error::{DxError, ErrorKind, Location, line_at};
use dx_semver::Version;
use toml_edit::DocumentMut;

#[derive(Debug)]
pub struct ParseFault {
    pub line: Option<usize>,
    pub message: String,
}

impl From<dx_lockfiles::Error> for ParseFault {
    #[inline]
    fn from(error: dx_lockfiles::Error) -> Self {
        Self {
            line: error.line(),
            message: error.to_string(),
        }
    }
}

impl From<dx_manifest::Error> for ParseFault {
    #[inline]
    fn from(error: dx_manifest::Error) -> Self {
        Self {
            line: error.line,
            message: error.message,
        }
    }
}

impl From<DxError> for ParseFault {
    #[inline]
    fn from(error: DxError) -> Self {
        Self {
            line: error.location().and_then(Location::line),
            message: error.message().to_owned(),
        }
    }
}

fn toml_document(text: &str) -> Result<DocumentMut, ParseFault> {
    text.parse()
        .map_err(|error: toml_edit::TomlError| ParseFault {
            line: error.span().map(|span| line_at(text, span.start)),
            message: error.message().to_owned(),
        })
}

pub trait Fetch {
    #[inline]
    fn digest(&self, _url: &str) -> Result<String, DxError> {
        Err(DxError::failure("this fetcher cannot read image digests"))
    }

    #[inline]
    fn download_sha256(&self, _url: &str) -> Result<String, DxError> {
        Err(DxError::failure("this fetcher cannot download files"))
    }
    fn get(&self, url: &str) -> Result<String, DxError>;

    #[inline]
    fn get_gzip(&self, _url: &str) -> Result<String, DxError> {
        Err(DxError::failure("this fetcher cannot read gzip files"))
    }
}

impl<F: Fn(&str) -> Result<String, DxError>> Fetch for F {
    #[inline]
    fn digest(&self, _url: &str) -> Result<String, DxError> {
        Err(DxError::failure("this fetcher cannot read image digests"))
    }

    #[inline]
    fn download_sha256(&self, _url: &str) -> Result<String, DxError> {
        Err(DxError::failure("this fetcher cannot download files"))
    }

    #[inline]
    fn get(&self, url: &str) -> Result<String, DxError> {
        self(url)
    }

    #[inline]
    fn get_gzip(&self, url: &str) -> Result<String, DxError> {
        self(url)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Candidate {
    pub current: String,
    pub latest: String,
    pub package: String,
    pub prerelease: bool,
    pub published: Option<String>,
    pub repo: Option<String>,
    pub set: String,
    pub tags: Option<(String, String)>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LookupError {
    pub location: Option<Location>,
    pub package: String,
    pub reason: String,
    pub set: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Overridden {
    pub package: String,
    pub requested: String,
    pub resolved: String,
    pub set: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Findings {
    pub candidates: Vec<Candidate>,
    pub errors: Vec<LookupError>,
    pub io_failed: bool,
    pub overridden: Vec<Overridden>,
    pub unknown: Vec<LookupError>,
}

impl Findings {
    #[inline]
    pub fn fail(&mut self, set: &str, package: &str, error: &DxError) {
        self.io_failed |= error.kind() == ErrorKind::Infra;
        self.errors.push(LookupError {
            location: error.location().cloned(),
            package: package.to_owned(),
            reason: error.message().to_owned(),
            set: set.to_owned(),
        });
    }

    #[inline]
    pub fn merge(&mut self, from: Self) {
        let Self {
            candidates,
            errors,
            io_failed,
            overridden,
            unknown,
        } = from;
        self.candidates.extend(candidates);
        self.errors.extend(errors);
        self.io_failed |= io_failed;
        self.overridden.extend(overridden);
        self.unknown.extend(unknown);
    }
}

pub(crate) struct Latest<V = String> {
    pub prerelease: bool,
    pub published: Option<String>,
    pub repo: Option<String>,
    pub version: V,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Registry {
    BazelReleases,
    Bcr,
    CodeDlang,
    Crates,
    Forge,
    Galaxy,
    GitHub,
    Go,
    Hackage,
    Hex,
    Image,
    JuliaGeneral,
    LuaRocksOrg,
    Maven,
    Mcr,
    Metacpan,
    Npm,
    Nuget,
    Opam,
    Packagist,
    PowerShellGallery,
    PubDev,
    Pypi,
    Rubygems,
    SwiftUrl,
    TerraformRegistry,
}

impl Registry {
    #[must_use]
    #[inline]
    pub fn url(self, package: &str) -> Option<String> {
        let url = match self {
            Self::Forge | Self::Image => return None,
            Self::Galaxy => format!(
                "https://galaxy.ansible.com/ui/repo/published/{}/",
                package.replace('.', "/")
            ),
            Self::Mcr => format!("https://{package}"),
            Self::PowerShellGallery => {
                format!("https://www.powershellgallery.com/packages/{package}")
            }
            Self::TerraformRegistry => match package.split_once('/') {
                Some(("registry.opentofu.org", provider)) => {
                    format!("https://search.opentofu.org/provider/{provider}")
                }
                Some((host, provider)) => format!("https://{host}/providers/{provider}"),
                None => return None,
            },
            Self::Bcr => format!("https://registry.bazel.build/modules/{package}"),
            Self::Hackage => format!("https://hackage.haskell.org/package/{package}"),
            Self::Crates => format!("https://crates.io/crates/{package}"),
            Self::Npm => format!("https://www.npmjs.com/package/{package}"),
            Self::Pypi => format!("https://pypi.org/project/{package}"),
            Self::Go => format!("https://pkg.go.dev/{package}"),
            Self::Maven => match package.split_once(':') {
                Some((group, artifact)) => {
                    format!("https://central.sonatype.com/artifact/{group}/{artifact}")
                }
                None => format!("https://central.sonatype.com/artifact/{package}"),
            },
            Self::Nuget => format!("https://www.nuget.org/packages/{package}"),
            Self::Rubygems => format!("https://rubygems.org/gems/{package}"),
            Self::Packagist => format!("https://packagist.org/packages/{package}"),
            Self::Metacpan => format!("https://metacpan.org/pod/{package}"),
            Self::SwiftUrl => format!("https://{package}/tags"),
            Self::Opam => format!("https://opam.ocaml.org/packages/{package}"),
            Self::PubDev => format!("https://pub.dev/packages/{package}"),
            Self::CodeDlang => format!("https://code.dlang.org/packages/{package}"),
            Self::Hex => format!("https://hex.pm/packages/{package}"),
            Self::JuliaGeneral => format!("https://juliahub.com/ui/Packages/General/{package}"),
            Self::LuaRocksOrg => format!("https://luarocks.org/search?q={package}"),
            Self::GitHub => format!("https://github.com/{package}/releases"),
            Self::BazelReleases => "https://github.com/bazelbuild/bazel/releases".to_owned(),
        };
        Some(url)
    }
}

#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
enum SuffixRun {
    Number(u64),
    Word(String),
}

#[must_use]
#[inline]
pub fn github_repo(url: &str) -> Option<String> {
    let trimmed_url = url.trim();
    let path = trimmed_url
        .strip_prefix("github:")
        .or_else(|| trimmed_url.split_once("github.com").map(|(_, rest)| rest))?;
    let mut parts = path.trim_start_matches([':', '/']).split('/');
    let owner = parts.next().filter(|part| !part.is_empty())?;
    let name = parts.next()?;
    let bare_name = name.strip_suffix(".git").unwrap_or(name);
    let repo_name = bare_name
        .split(['#', '?'])
        .next()
        .filter(|part| !part.is_empty())?;
    Some(format!("{owner}/{repo_name}"))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Origin {
    Public,
    Withheld(String),
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum Origins {
    Locked(BTreeMap<String, Origin>),
    #[default]
    Public,
    Unreadable,
}

impl Origins {
    #[inline]
    pub fn locked(found: impl IntoIterator<Item = (String, Origin)>) -> Self {
        Self::Locked(
            found
                .into_iter()
                .map(|(name, origin)| (name.to_ascii_lowercase(), origin))
                .collect(),
        )
    }

    #[must_use]
    #[inline]
    pub fn listed(&self, package: &str) -> Option<&Origin> {
        let Self::Locked(ref locked) = *self else {
            return None;
        };
        locked.get(&package.to_ascii_lowercase()).or_else(|| {
            let folded = pep503_name(package);
            locked
                .iter()
                .find(|&(name, _)| pep503_name(name) == folded)
                .map(|(_, origin)| origin)
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Scope<'src> {
    pub only: &'src [String],
    pub origins: &'src Origins,
}

impl<'src> Scope<'src> {
    #[must_use]
    #[inline]
    pub const fn public(only: &'src [String]) -> Self {
        Self {
            only,
            origins: &Origins::Public,
        }
    }

    pub(crate) fn may_look_up(self, set: &str, package: &str, found: &mut Findings) -> bool {
        let reason = match *self.origins {
            Origins::Public => return true,
            Origins::Unreadable => return false,
            Origins::Locked(ref locked) => match locked.get(&package.to_ascii_lowercase()) {
                Some(&Origin::Public) => return true,
                Some(Origin::Withheld(withheld)) => withheld.clone(),
                None => {
                    "the lock file does not list it, so dx does not know its registry".to_owned()
                }
            },
        };
        found.unknown.push(LookupError {
            location: None,
            package: package.to_owned(),
            reason,
            set: set.to_owned(),
        });
        false
    }
}

#[must_use]
#[inline]
pub fn wanted(only: &[String], package: &str) -> bool {
    only.is_empty() || only.iter().any(|name| name == package)
}

pub(crate) fn compare_declared(
    set: &str,
    declared: impl IntoIterator<Item = (String, String)>,
    scope: Scope<'_>,
    newer: fn(&str, &str) -> Ordering,
    lookup: impl FnMut(&str) -> Result<Option<Latest>, DxError>,
) -> Findings {
    list_outdated(
        set,
        declared,
        scope,
        |latest, current| Ok(newer(latest, current) == Ordering::Greater),
        lookup,
    )
}

pub(crate) fn list_outdated<V: ToString>(
    set: &str,
    declared: impl IntoIterator<Item = (String, String)>,
    scope: Scope<'_>,
    outdated: impl Fn(&V, &str) -> Result<bool, DxError>,
    mut lookup: impl FnMut(&str) -> Result<Option<Latest<V>>, DxError>,
) -> Findings {
    let mut found = Findings::default();
    let mut packages: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (package, version) in declared {
        let versions = packages.entry(package).or_default();
        if !versions.contains(&version) {
            versions.push(version);
        }
    }
    for (package, versions) in packages {
        if !wanted(scope.only, &package) || !scope.may_look_up(set, &package, &mut found) {
            continue;
        }
        let error = |reason: &DxError| LookupError {
            location: None,
            package: package.clone(),
            reason: reason.to_string(),
            set: set.to_owned(),
        };
        let latest = match lookup(&package) {
            Ok(Some(latest)) => latest,
            Ok(None) => continue,
            Err(reason) => {
                found.errors.push(error(&reason));
                continue;
            }
        };
        for current in versions {
            match outdated(&latest.version, &current) {
                Ok(true) => found.candidates.push(Candidate {
                    current,
                    latest: latest.version.to_string(),
                    package: package.clone(),
                    prerelease: latest.prerelease,
                    published: latest.published.clone(),
                    repo: latest.repo.clone(),
                    set: set.to_owned(),
                    tags: None,
                }),
                Ok(false) => {}
                Err(reason) => found.errors.push(error(&reason)),
            }
        }
    }
    found
}

pub(crate) fn strip_build(version: &str) -> String {
    version.split('+').next().unwrap_or(version).to_owned()
}

pub(crate) fn semver_cmp(left: &str, right: &str) -> Ordering {
    match (Version::parse(left), Version::parse(right)) {
        (Ok(low), Ok(high)) => low.cmp(&high),
        (low, high) => low.is_ok().cmp(&high.is_ok()).then_with(|| left.cmp(right)),
    }
}

pub(crate) fn release_cmp(left: &str, right: &str) -> Ordering {
    let split = |text: &'_ str| -> (String, String) {
        let end = text
            .find(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
            .unwrap_or(text.len());
        let (core, suffix) = text.split_at(end);
        (
            core.trim_end_matches('.').to_owned(),
            suffix.trim_start_matches(['.', '-']).to_owned(),
        )
    };
    let (core_a, suffix_a) = split(left);
    let (core_b, suffix_b) = split(right);
    semver_cmp(&core_a, &core_b).then_with(|| match (suffix_a.is_empty(), suffix_b.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => suffix_runs(&suffix_a)
            .cmp(&suffix_runs(&suffix_b))
            .then_with(|| suffix_a.cmp(&suffix_b)),
    })
}

fn suffix_runs(suffix: &str) -> Vec<SuffixRun> {
    let mut runs = Vec::new();
    let mut rest = suffix;
    while let Some(first) = rest.chars().next() {
        let class = |ch: char| (ch.is_ascii_digit(), ch.is_alphabetic());
        if class(first) == (false, false) {
            let Some(tail) = rest.strip_prefix(first) else {
                break;
            };
            rest = tail;
            continue;
        }
        let end = rest
            .find(|ch: char| class(ch) != class(first))
            .unwrap_or(rest.len());
        let (run, tail) = rest.split_at(end);
        runs.push(match run.parse() {
            Ok(number) if first.is_ascii_digit() => SuffixRun::Number(number),
            _ => SuffixRun::Word(run.to_lowercase()),
        });
        rest = tail;
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::Findings;
    use super::{Latest, Registry, Scope, compare_declared, github_repo, release_cmp, semver_cmp};
    use core::cmp::Ordering;
    use dx_error::DxError;

    #[test]
    fn github_repo_reads_the_usual_url_shapes() {
        for url in [
            "git+https://github.com/o/r.git",
            "https://github.com/o/r/tree/main",
            "git@github.com:o/r.git",
            "github:o/r",
        ] {
            assert_eq!(github_repo(url).as_deref(), Some("o/r"), "{url}");
        }
        assert_eq!(github_repo("https://gitlab.com/o/r"), None);
        assert_eq!(github_repo("https://github.com/o"), None);
    }

    #[test]
    fn registry_urls_for_every_ecosystem() {
        let url = |right: Registry, path: &str| right.url(path).expect("url");
        assert_eq!(
            url(Registry::Go, "golang.org/x/text"),
            "https://pkg.go.dev/golang.org/x/text"
        );
        assert_eq!(
            url(Registry::Maven, "com.google.guava:guava"),
            "https://central.sonatype.com/artifact/com.google.guava/guava"
        );
        assert_eq!(
            url(Registry::Nuget, "Newtonsoft.Json"),
            "https://www.nuget.org/packages/Newtonsoft.Json"
        );
        assert_eq!(
            url(Registry::Rubygems, "rake"),
            "https://rubygems.org/gems/rake"
        );
        assert_eq!(
            url(Registry::GitHub, "actions/checkout"),
            "https://github.com/actions/checkout/releases"
        );
        assert_eq!(
            url(Registry::Galaxy, "community.general"),
            "https://galaxy.ansible.com/ui/repo/published/community/general/"
        );
        assert_eq!(
            url(
                Registry::TerraformRegistry,
                "registry.terraform.io/hashicorp/null"
            ),
            "https://registry.terraform.io/providers/hashicorp/null"
        );
        assert_eq!(Registry::Forge.url("fsparse"), None);
        assert_eq!(
            url(Registry::BazelReleases, ".bazelversion"),
            "https://github.com/bazelbuild/bazel/releases"
        );
    }

    #[test]
    fn semver_cmp_pads_missing_segments_with_zero() {
        assert_eq!(semver_cmp("1.0", "1.0.0"), Ordering::Equal);
        assert_eq!(semver_cmp("1.10", "1.9"), Ordering::Greater);
        assert_eq!(semver_cmp("1.2", "1.2.1"), Ordering::Less);
    }

    #[test]
    fn semver_cmp_sorts_a_prerelease_below_its_release_and_text_below_versions() {
        assert_eq!(semver_cmp("1.2.3-rc1", "1.2.3"), Ordering::Less);
        assert_eq!(semver_cmp("1.2.3rc1", "1.2.3-rc1"), Ordering::Equal);
        assert_eq!(semver_cmp("1.2.3-rc1", "1.2.2"), Ordering::Greater);
        assert_eq!(semver_cmp("latest", "0.0.1"), Ordering::Less);
    }

    #[test]
    fn release_cmp_puts_suffixed_versions_below_the_release() {
        assert_eq!(release_cmp("2.1.0", "2.1.0-rc.1"), Ordering::Greater);
        assert_eq!(release_cmp("2.1.0-rc.2", "2.1.0-rc.1"), Ordering::Greater);
        assert_eq!(release_cmp("8.0.0", "8.0.0.rc1"), Ordering::Greater);
        assert_eq!(release_cmp("1.10", "1.9"), Ordering::Greater);
    }

    #[test]
    fn release_cmp_orders_suffixes_by_word_then_number() {
        for (newer, older) in [
            ("1.0.0-beta.2", "1.0.0-alpha.3"),
            ("8.0.0.rc10", "8.0.0.rc9"),
            ("1.0.0-RC1", "1.0.0-beta2"),
            ("1.0.0-rc.1.1", "1.0.0-rc.1"),
            ("1.0.0-alpha.beta", "1.0.0-alpha.1"),
        ] {
            assert_eq!(release_cmp(newer, older), Ordering::Greater, "{newer}");
            assert_eq!(release_cmp(older, newer), Ordering::Less, "{older}");
        }
        assert_eq!(release_cmp("1.0.0-rc.1", "1.0.0-rc.1"), Ordering::Equal);
    }

    fn latest(version: &str) -> Latest {
        Latest {
            prerelease: false,
            published: Some("2024-01-01".to_owned()),
            repo: None,
            version: version.to_owned(),
        }
    }

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|item| (item.0.to_owned(), item.1.to_owned()))
            .collect()
    }

    #[test]
    fn compare_declared_reports_each_older_version_once() {
        let declared = pairs(&[("a", "1.0"), ("a", "1.0"), ("a", "2.0"), ("a", "3.0")]);
        let found = compare_declared("s", declared, Scope::public(&[]), release_cmp, |_| {
            Ok(Some(latest("2.0")))
        });
        let currents: Vec<_> = found
            .candidates
            .iter()
            .map(|cand| cand.current.as_str())
            .collect();
        assert_eq!(currents, ["1.0"]);
        assert_eq!(found.candidates[0].latest, "2.0");
        assert_eq!(found.candidates[0].published.as_deref(), Some("2024-01-01"));
    }

    #[test]
    fn compare_declared_skips_unwanted_packages() {
        let declared = pairs(&[("a", "1.0"), ("b", "1.0")]);
        let mut looked = Vec::new();
        let found = compare_declared(
            "s",
            declared,
            Scope::public(&["b".to_owned()]),
            release_cmp,
            |name| {
                looked.push(name.to_owned());
                Ok(Some(latest("2.0")))
            },
        );
        assert_eq!(looked, ["b"]);
        assert_eq!(found.candidates.len(), 1);
    }

    #[test]
    fn compare_declared_records_failed_lookups_and_continues() {
        let declared = pairs(&[("a", "1.0"), ("b", "1.0")]);
        let found = compare_declared("s", declared, Scope::public(&[]), release_cmp, |name| {
            if name == "a" {
                Err(DxError::failure("boom"))
            } else {
                Ok(Some(latest("2.0")))
            }
        });
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].package, "a");
        assert_eq!(found.errors[0].reason, "boom");
        assert_eq!(found.candidates.len(), 1);
    }

    #[test]
    fn compare_declared_skips_packages_the_lookup_declines() {
        let declared = pairs(&[("a", "1.0")]);
        let found = compare_declared("s", declared, Scope::public(&[]), release_cmp, |_| Ok(None));
        assert_eq!(found, Findings::default());
    }
}
