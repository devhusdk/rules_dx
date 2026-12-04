use dx_error::DxError;
use dx_semver::Version;
use std::collections::BTreeMap;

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
pub mod luarocks;
pub mod maven;
pub mod npm;
pub mod nuget;
pub mod opam;
pub mod pub_dev;
pub mod pypi;
pub mod ruby;
pub mod swiftpm;

pub trait Fetch {
    fn get(&self, url: &str) -> Result<String, DxError>;

    fn download_sha256(&self, _url: &str) -> Result<String, DxError> {
        Err(DxError::failure("this fetcher cannot download files"))
    }

    fn digest(&self, _url: &str) -> Result<String, DxError> {
        Err(DxError::failure("this fetcher cannot read image digests"))
    }
}

impl<F: Fn(&str) -> Result<String, DxError>> Fetch for F {
    fn get(&self, url: &str) -> Result<String, DxError> {
        self(url)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Candidate {
    pub set: String,
    pub package: String,
    pub current: String,
    pub latest: String,
    pub published: Option<String>,
    pub prerelease: bool,
    pub repo: Option<String>,
    pub tags: Option<(String, String)>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LookupError {
    pub set: String,
    pub package: String,
    pub reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Overridden {
    pub set: String,
    pub package: String,
    pub requested: String,
    pub resolved: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Findings {
    pub candidates: Vec<Candidate>,
    pub errors: Vec<LookupError>,
    pub unknown: Vec<LookupError>,
    pub overridden: Vec<Overridden>,
}

#[must_use]
pub fn github_repo(url: &str) -> Option<String> {
    let url = url.trim();
    let path = url
        .strip_prefix("github:")
        .or_else(|| url.split_once("github.com").map(|(_, rest)| rest))?;
    let mut parts = path.trim_start_matches([':', '/']).split('/');
    let owner = parts.next().filter(|part| !part.is_empty())?;
    let name = parts.next()?;
    let name = name.strip_suffix(".git").unwrap_or(name);
    let name = name
        .split(['#', '?'])
        .next()
        .filter(|part| !part.is_empty())?;
    Some(format!("{owner}/{name}"))
}

#[must_use]
pub fn wanted(only: &[String], package: &str) -> bool {
    only.is_empty() || only.iter().any(|name| name == package)
}

pub(in crate) struct Latest {
    pub version: String,
    pub published: Option<String>,
    pub prerelease: bool,
    pub repo: Option<String>,
}

pub(in crate) fn compare_declared(
    set: &str,
    declared: impl IntoIterator<Item = (String, String)>,
    only: &[String],
    newer: fn(&str, &str) -> Ordering,
    mut lookup: impl FnMut(&str) -> Result<Option<Latest>, DxError>,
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
        if !wanted(only, &package) {
            continue;
        }
        let latest = match lookup(&package) {
            Ok(Some(latest)) => latest,
            Ok(None) => continue,
            Err(reason) => {
                found.errors.push(LookupError {
                    set: set.to_owned(),
                    package,
                    reason: reason.to_string(),
                });
                continue;
            }
        };
        for current in versions {
            if newer(&latest.version, &current) == Ordering::Greater {
                found.candidates.push(Candidate {
                    set: set.to_owned(),
                    package: package.clone(),
                    current,
                    latest: latest.version.clone(),
                    published: latest.published.clone(),
                    prerelease: latest.prerelease,
                    repo: latest.repo.clone(),
                    tags: None,
                });
            }
        }
    }
    found
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Registry {
    Bcr,
    Hackage,
    Crates,
    Npm,
    Pypi,
    Go,
    Maven,
    Nuget,
    Rubygems,
    Packagist,
    Metacpan,
    SwiftUrl,
    Opam,
    PubDev,
    CodeDlang,
    Hex,
    JuliaGeneral,
    LuaRocksOrg,
    GitHub,
    BazelReleases,
}

impl Registry {
    #[must_use]
    pub fn url(self, package: &str) -> String {
        match self {
            Registry::Bcr => format!("https://registry.bazel.build/modules/{package}"),
            Registry::Hackage => format!("https://hackage.haskell.org/package/{package}"),
            Registry::Crates => format!("https://crates.io/crates/{package}"),
            Registry::Npm => format!("https://www.npmjs.com/package/{package}"),
            Registry::Pypi => format!("https://pypi.org/project/{package}"),
            Registry::Go => format!("https://pkg.go.dev/{package}"),
            Registry::Maven => match package.split_once(':') {
                Some((group, artifact)) => {
                    format!("https://central.sonatype.com/artifact/{group}/{artifact}")
                }
                None => format!("https://central.sonatype.com/artifact/{package}"),
            },
            Registry::Nuget => format!("https://www.nuget.org/packages/{package}"),
            Registry::Rubygems => format!("https://rubygems.org/gems/{package}"),
            Registry::Packagist => format!("https://packagist.org/packages/{package}"),
            Registry::Metacpan => format!("https://metacpan.org/pod/{package}"),
            Registry::SwiftUrl => format!("https://{package}/tags"),
            Registry::Opam => format!("https://opam.ocaml.org/packages/{package}"),
            Registry::PubDev => format!("https://pub.dev/packages/{package}"),
            Registry::CodeDlang => format!("https://code.dlang.org/packages/{package}"),
            Registry::Hex => format!("https://hex.pm/packages/{package}"),
            Registry::JuliaGeneral => format!("https://juliahub.com/ui/Packages/General/{package}"),
            Registry::LuaRocksOrg => format!("https://luarocks.org/search?q={package}"),
            Registry::GitHub => format!("https://github.com/{package}/releases"),
            Registry::BazelReleases => "https://github.com/bazelbuild/bazel/releases".to_owned(),
        }
    }
}

pub(in crate) fn unquote(text: &str) -> Option<&str> {
    let quote = text
        .chars()
        .next()
        .filter(|cand| matches!(cand, '"' | '\''))?;
    text.strip_prefix(quote)?
        .split_once(quote)
        .map(|(inside, _)| inside)
}

pub(in crate) fn semver_cmp(first: &ssecondr, b: &str) -> Ordering {
    match (Version::parse(first), Version::pasecondse(b)) {
        (Ok(left), Ok(right)) => left.cmp(&right),
        (left, right) => left
            .is_ok()
            .cmp(&right.is_ok())
            .then_with(|| first.secondmp(b)),
    }
}

pub(in crate) fn release_cmp(first: &ssecondr, b: &str) -> Ordering {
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
    let (core_a, suffix_a) = split(first);
    let (core_b, suffix_b) = split(second);
    semver_cmp(&core_a, &core_b).then_with(|| match (suffix_a.is_empty(), suffix_b.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => suffix_runs(&suffix_a)
            .cmp(&suffix_runs(&suffix_b))
            .then_with(|| suffix_a.cmp(&suffix_b)),
    })
}

#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
enum SuffixRun {
    Number(u64),
    Word(String),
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
    use super::{Latest, Registry, compare_declared, github_repo, release_cmp, semver_cmp};
    use dx_error::DxError;
    use std::cmp::Ordering;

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
        let url = |right: Registry, path: &str| right.url(path);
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
            version: version.to_owned(),
            published: Some("2024-01-01".to_owned()),
            prerelease: false,
            repo: None,
        }
    }

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(path, value)| ((*path).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn compare_declared_reports_each_older_version_once() {
        let declared = pairs(&[("a", "1.0"), ("a", "1.0"), ("a", "2.0"), ("a", "3.0")]);
        let found = compare_declared("s", declared, &[], release_cmp, |_| Ok(Some(latest("2.0"))));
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
        let found = compare_declared("s", declared, &["b".to_owned()], release_cmp, |name| {
            looked.push(name.to_owned());
            Ok(Some(latest("2.0")))
        });
        assert_eq!(looked, ["b"]);
        assert_eq!(found.candidates.len(), 1);
    }

    #[test]
    fn compare_declared_records_failed_lookups_and_continues() {
        let declared = pairs(&[("a", "1.0"), ("b", "1.0")]);
        let found = compare_declared("s", declared, &[], release_cmp, |name| {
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
        let found = compare_declared("s", declared, &[], release_cmp, |_| Ok(None));
        assert_eq!(found, Findings::default());
    }
}
