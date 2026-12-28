use super::{Candidate, Fetch, Findings, LookupError, Scope, release_cmp, wanted};
use core::cmp::Ordering;
use dx_error::DxError;
use dx_lockfiles::hub::Package;
use semver::Version;
use serde_json::Value;

const GALAXY: &str = "https://galaxy.ansible.com";
const POWERSHELL_GALLERY: &str = "https://www.powershellgallery.com";
const MCR: &str = "mcr.microsoft.com";
const PROVIDER_HOSTS: [&str; 2] = ["registry.terraform.io", "registry.opentofu.org"];
const GITHUB_API: &str = "https://api.github.com";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    AnsibleGalaxy,
    GitHubTags,
    Mcr,
    PowerShellGallery,
    TerraformRegistry,
}

struct Newest {
    published: Option<String>,
    repo: Option<String>,
    tags: Option<(String, String)>,
    version: String,
}

enum Lookup {
    Found(Newest),
    Unknown(String),
}

#[inline]
pub fn outdated(
    source: Source,
    set: &str,
    packages: &[Package],
    scope: Scope<'_>,
    prereleases: bool,
    fetch: &dyn Fetch,
) -> Findings {
    let mut found = Findings::default();
    for package in packages {
        let name = &package.name;
        if !wanted(scope.only, name) || !scope.may_look_up(set, name, &mut found) {
            continue;
        }
        let entry = |reason: String| LookupError {
            location: None,
            package: name.clone(),
            reason,
            set: set.to_owned(),
        };
        let newest = match lookup(source, package, prereleases, fetch) {
            Ok(Lookup::Found(newest)) => newest,
            Ok(Lookup::Unknown(reason)) => {
                found.unknown.push(entry(reason));
                continue;
            }
            Err(error) => {
                found.errors.push(entry(error.to_string()));
                continue;
            }
        };
        let current = if newest.tags.is_some() {
            package.version.trim_start_matches('v')
        } else {
            &package.version
        };
        if release_cmp(&newest.version, current) != Ordering::Greater {
            continue;
        }
        found.candidates.push(Candidate {
            current: current.to_owned(),
            prerelease: newest.version.contains('-'),
            latest: newest.version,
            package: name.clone(),
            published: newest.published,
            repo: newest.repo,
            set: set.to_owned(),
            tags: newest.tags,
        });
    }
    found
}

fn lookup(
    source: Source,
    package: &Package,
    prereleases: bool,
    fetch: &dyn Fetch,
) -> Result<Lookup, DxError> {
    match source {
        Source::AnsibleGalaxy => galaxy(package, prereleases, fetch),
        Source::GitHubTags => github_tags(package, prereleases, fetch),
        Source::Mcr => mcr(package, prereleases, fetch),
        Source::PowerShellGallery => powershell(package, prereleases, fetch),
        Source::TerraformRegistry => terraform(package, prereleases, fetch),
    }
}

fn comes_from(package: &Package, registry: &str) -> bool {
    !package.urls.is_empty()
        && package.urls.iter().all(|url| {
            url.strip_prefix(registry)
                .is_some_and(|rest| rest.starts_with('/'))
        })
}

fn found(version: String, published: Option<String>) -> Lookup {
    Lookup::Found(Newest {
        published,
        repo: None,
        tags: None,
        version,
    })
}

fn json(body: &str) -> Result<Value, DxError> {
    serde_json::from_str(body).map_err(|error| DxError::failure(error.to_string()))
}

fn highest<'body>(
    versions: impl Iterator<Item = (&'body str, Option<&'body str>)>,
    prereleases: bool,
) -> Result<Lookup, DxError> {
    versions
        .filter(|&(version, _)| {
            version.starts_with(|ch: char| ch.is_ascii_digit())
                && (prereleases || !version.contains('-'))
        })
        .max_by(|left, right| release_cmp(left.0, right.0))
        .map(|(version, published)| found(version.to_owned(), published.map(str::to_owned)))
        .ok_or_else(|| DxError::failure("no version"))
}

fn entries<'body>(body: &'body Value, key: &str) -> Result<&'body [Value], DxError> {
    body.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| DxError::failure(format!("the registry answer has no {key}")))
}

fn galaxy(package: &Package, prereleases: bool, fetch: &dyn Fetch) -> Result<Lookup, DxError> {
    if !comes_from(package, GALAXY) {
        return Ok(Lookup::Unknown("it is not from Ansible Galaxy".to_owned()));
    }
    let Some((namespace, collection)) = package.name.split_once('.') else {
        return Err(DxError::failure("the name is not namespace.collection"));
    };
    let body = json(&fetch.get(&format!(
        "{GALAXY}/api/v3/plugin/ansible/content/published/collections/index/{namespace}/{collection}/versions/?limit=100"
    ))?)?;
    highest(
        entries(&body, "data")?.iter().filter_map(|entry| {
            Some((
                entry.get("version")?.as_str()?,
                entry.get("created_at").and_then(Value::as_str),
            ))
        }),
        prereleases,
    )
}

fn terraform(package: &Package, prereleases: bool, fetch: &dyn Fetch) -> Result<Lookup, DxError> {
    let Some((host, provider)) = package
        .name
        .split_once('/')
        .filter(|&(host, _)| PROVIDER_HOSTS.contains(&host))
    else {
        return Ok(Lookup::Unknown(
            "dx reads the public Terraform and OpenTofu registries only".to_owned(),
        ));
    };
    let body = json(&fetch.get(&format!("https://{host}/v1/providers/{provider}/versions"))?)?;
    highest(
        entries(&body, "versions")?
            .iter()
            .filter_map(|entry| Some((entry.get("version")?.as_str()?, None))),
        prereleases,
    )
}

fn mcr(package: &Package, prereleases: bool, fetch: &dyn Fetch) -> Result<Lookup, DxError> {
    let Some(path) = package
        .name
        .strip_prefix(MCR)
        .and_then(|rest| rest.strip_prefix('/'))
    else {
        return Ok(Lookup::Unknown(format!("dx reads {MCR} modules only")));
    };
    let body = json(&fetch.get(&format!("https://{MCR}/v2/{path}/tags/list"))?)?;
    highest(
        entries(&body, "tags")?
            .iter()
            .filter_map(|tag| Some((tag.as_str()?, None))),
        prereleases,
    )
}

fn element<'xml>(xml: &'xml str, name: &str) -> Option<&'xml str> {
    let (_, rest) = xml.split_once(&format!("<d:{name}"))?;
    let (_, value) = rest.split_once('>')?;
    value.split_once('<').map(|(text, _)| text)
}

fn powershell(package: &Package, prereleases: bool, fetch: &dyn Fetch) -> Result<Lookup, DxError> {
    if !comes_from(package, POWERSHELL_GALLERY) {
        return Ok(Lookup::Unknown(
            "it is not from the PowerShell Gallery".to_owned(),
        ));
    }
    let latest = if prereleases {
        "IsAbsoluteLatestVersion"
    } else {
        "IsLatestVersion"
    };
    let name = &package.name;
    let body = fetch.get(&format!(
        "{POWERSHELL_GALLERY}/api/v2/FindPackagesById()?id='{name}'&$filter={latest}%20eq%20true"
    ))?;
    body.split("<entry>")
        .skip(1)
        .find(|entry| element(entry, "Id").is_some_and(|id| id.eq_ignore_ascii_case(name)))
        .and_then(|entry| {
            let version = element(entry, "Version")?;
            Some(found(
                version.to_owned(),
                element(entry, "Published").map(str::to_owned),
            ))
        })
        .ok_or_else(|| DxError::failure("no version"))
}

fn tagged_archive(url: &str) -> Option<(String, &str)> {
    let path = url.strip_prefix("https://github.com/")?;
    let mut parts = path.splitn(4, '/');
    let repo = format!("{}/{}", parts.next()?, parts.next()?);
    let kind = parts.next()?;
    let rest = parts.next()?;
    let tag = match kind {
        "archive" => {
            let file = rest.strip_prefix("refs/tags/").unwrap_or(rest);
            [".tar.gz", ".zip", ".tar.xz", ".tar.zst", ".tar.bz2"]
                .iter()
                .find_map(|suffix| file.strip_suffix(suffix))?
        }
        "releases" => rest.strip_prefix("download/")?.split('/').next()?,
        _ => return None,
    };
    Some((repo, tag))
}

fn tag_version(tag: &str) -> Option<Version> {
    Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()
}

fn github_tags(package: &Package, prereleases: bool, fetch: &dyn Fetch) -> Result<Lookup, DxError> {
    let Some((repo, tag)) = package.urls.iter().find_map(|url| tagged_archive(url)) else {
        return Ok(Lookup::Unknown(
            "dx reads new versions from GitHub release tags only".to_owned(),
        ));
    };
    if tag_version(tag).is_none() {
        return Ok(Lookup::Unknown(format!(
            "it is locked to {tag}, which is not a version tag"
        )));
    }
    let body = json(&fetch.get(&format!("{GITHUB_API}/repos/{repo}/tags?per_page=100"))?)?;
    let (version, newest) = body
        .as_array()
        .ok_or_else(|| DxError::failure("GitHub did not list the tags"))?
        .iter()
        .filter_map(|entry| entry.get("name")?.as_str())
        .filter_map(|name| Some((tag_version(name)?, name)))
        .filter(|(version, _)| prereleases || version.pre.is_empty())
        .max()
        .ok_or_else(|| DxError::failure("no version tag"))?;
    Ok(Lookup::Found(Newest {
        published: None,
        repo: Some(repo),
        tags: Some((tag.to_owned(), newest.to_owned())),
        version: version.to_string(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str, version: &str, url: &str) -> Package {
        Package {
            name: name.to_owned(),
            urls: vec![url.to_owned()],
            version: version.to_owned(),
        }
    }

    fn registries(url: &str) -> Result<String, DxError> {
        let gallery = "https://www.powershellgallery.com/api/v2/FindPackagesById()?id='Pester'";
        Ok(match url {
            "https://galaxy.ansible.com/api/v3/plugin/ansible/content/published/collections/index/community/general/versions/?limit=100" => {
                r#"{"data":[{"version":"10.0.0-beta1"},{"version":"9.2.0","created_at":"2026-03-01T00:00:00Z"},{"version":"9.10.0","created_at":"2026-05-01T00:00:00Z"}]}"#
            }
            "https://registry.terraform.io/v1/providers/hashicorp/null/versions" => {
                r#"{"versions":[{"version":"3.2.4"},{"version":"3.10.0"},{"version":"4.0.0-rc1"}]}"#
            }
            "https://mcr.microsoft.com/v2/bicep/avm/res/net/tags/list" => {
                r#"{"tags":["0.2.0","0.10.0","latest"]}"#
            }
            "https://api.github.com/repos/o/fsparse/tags?per_page=100" => {
                r#"[{"name":"v1.3.0"},{"name":"v1.2.0"},{"name":"docs"}]"#
            }
            _ if url == format!("{gallery}&$filter=IsLatestVersion%20eq%20true") => {
                "<feed><entry><d:Id>Format-Pester</d:Id><d:Version>9.0.0</d:Version></entry><entry><d:Id>Pester</d:Id><d:Version>6.3.0</d:Version><d:Published m:type=\"Edm.DateTime\">2026-12-05T09:42:41</d:Published></entry></feed>"
            }
            _ => return Err(DxError::failure("HTTP 404")),
        }
        .to_owned())
    }

    fn run(source: Source, package: Package, prereleases: bool) -> Findings {
        outdated(
            source,
            "deps",
            &[package],
            Scope::public(&[]),
            prereleases,
            &registries,
        )
    }

    fn listed(found: &Findings) -> Vec<(&str, &str)> {
        found
            .candidates
            .iter()
            .map(|candidate| (candidate.current.as_str(), candidate.latest.as_str()))
            .collect()
    }

    #[test]
    fn every_source_lists_the_newest_release() {
        let cases = [
            (
                Source::AnsibleGalaxy,
                package(
                    "community.general",
                    "9.0.0",
                    "https://galaxy.ansible.com/x.tar.gz",
                ),
                ("9.0.0", "9.10.0"),
            ),
            (
                Source::TerraformRegistry,
                package(
                    "registry.terraform.io/hashicorp/null",
                    "3.2.4",
                    "https://releases.hashicorp.com/x.zip",
                ),
                ("3.2.4", "3.10.0"),
            ),
            (
                Source::Mcr,
                package("mcr.microsoft.com/bicep/avm/res/net", "0.1.0", ""),
                ("0.1.0", "0.10.0"),
            ),
            (
                Source::PowerShellGallery,
                package(
                    "Pester",
                    "5.7.1",
                    "https://www.powershellgallery.com/api/v2/package/Pester/5.7.1",
                ),
                ("5.7.1", "6.3.0"),
            ),
            (
                Source::GitHubTags,
                package(
                    "fsparse",
                    "v1.2.0",
                    "https://github.com/o/fsparse/archive/v1.2.0.tar.gz",
                ),
                ("1.2.0", "1.3.0"),
            ),
        ];
        for (source, locked, expected) in cases {
            let found = run(source, locked, false);
            assert_eq!(listed(&found), [expected], "{source:?} {found:?}");
        }
    }

    #[test]
    fn prereleases_need_the_flag() {
        let locked = package(
            "community.general",
            "9.10.0",
            "https://galaxy.ansible.com/x.tar.gz",
        );
        assert_eq!(
            run(Source::AnsibleGalaxy, locked.clone(), false),
            Findings::default()
        );
        let found = run(Source::AnsibleGalaxy, locked, true);
        assert_eq!(listed(&found), [("9.10.0", "10.0.0-beta1")]);
        assert!(found.candidates[0].prerelease);
    }

    #[test]
    fn a_package_from_elsewhere_is_unknown_and_never_looked_up() {
        for (source, locked) in [
            (
                Source::AnsibleGalaxy,
                package("corp.secret", "1.0.0", "https://hub.corp/x.tar.gz"),
            ),
            (
                Source::TerraformRegistry,
                package("tf.corp/a/b", "1.0.0", "https://tf.corp/x.zip"),
            ),
            (
                Source::Mcr,
                package("corp.azurecr.io/bicep/net", "1.0.0", ""),
            ),
            (
                Source::PowerShellGallery,
                package("Secret", "1.0.0", "https://feed.corp/x"),
            ),
            (
                Source::GitHubTags,
                package("base", "N-V-__8AAB", "https://example.com/base.zip"),
            ),
            (
                Source::GitHubTags,
                package("dev", "abc", "https://github.com/o/r/archive/abc.tar.gz"),
            ),
        ] {
            let found = outdated(
                source,
                "deps",
                &[locked],
                Scope::public(&[]),
                false,
                &|url: &str| Err(DxError::failure(format!("looked up {url}"))),
            );
            assert_eq!(found.unknown.len(), 1, "{source:?} {found:?}");
            assert_eq!(found.errors, []);
        }
    }

    #[test]
    fn a_failed_lookup_is_an_error() {
        let found = run(
            Source::TerraformRegistry,
            package("registry.terraform.io/a/gone", "1.0.0", ""),
            false,
        );
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].reason, "HTTP 404");
    }
}
