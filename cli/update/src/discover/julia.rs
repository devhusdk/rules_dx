use dx_error::DxError;
use dx_lockfiles::julia::{Package, Project, Release};

use super::{Fetch, Findings, Latest, Scope, compare_declared, release_cmp, strip_build};
use core::cmp::Ordering;
use toml_edit::{DocumentMut, Item};

pub const DEFAULT_BASE: &str = "https://raw.githubusercontent.com/JuliaRegistries/General/master";

#[inline]
pub fn outdated(
    set: &str,
    projects: &[Project],
    manifests: &[Vec<Package>],
    scope: Scope<'_>,
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let declared = manifests
        .iter()
        .flatten()
        .filter(|package| {
            projects
                .iter()
                .any(|project| project.deps.contains_key(&package.name))
        })
        .filter_map(|package| match package.release {
            Release::Version(ref version) => Some((package.name.clone(), strip_build(version))),
            Release::Git | Release::Path | Release::Stdlib => None,
        });
    compare_declared(set, declared, scope, release_cmp, |name| {
        let latest = fetch
            .get(&registered(base, name, "Versions.toml"))
            .and_then(|body| newest(&body, prereleases))?;
        Ok(Some(Latest {
            prerelease: latest.contains('-'),
            published: None,
            repo: None,
            version: latest,
        }))
    })
}

#[inline]
pub fn latest_stable(name: &str, base: &str, fetch: &dyn Fetch) -> Result<String, DxError> {
    let body = fetch.get(&registered(base, name, "Versions.toml"))?;
    newest(&body, false)
}

#[inline]
pub fn uuid(name: &str, base: &str, fetch: &dyn Fetch) -> Result<String, DxError> {
    let body = fetch.get(&registered(base, name, "Package.toml"))?;
    let doc: DocumentMut = body
        .parse()
        .map_err(|error| DxError::failure(format!("invalid Package.toml: {error}")))?;
    doc.get("uuid")
        .and_then(Item::as_str)
        .map(str::to_owned)
        .ok_or_else(|| DxError::failure("no uuid in Package.toml"))
}

fn registered(base: &str, name: &str, file: &str) -> String {
    let first = name.chars().next().unwrap_or('_').to_ascii_uppercase();
    let folder = if name.ends_with("_jll") {
        "jll/"
    } else {
        ""
    };
    format!("{base}/{folder}{first}/{name}/{file}")
}

fn newest(body: &str, prereleases: bool) -> Result<String, DxError> {
    let doc: DocumentMut = body
        .parse()
        .map_err(|error| DxError::failure(format!("invalid Versions.toml: {error}")))?;
    let mut best: Option<String> = None;
    for (version, entry) in doc.iter() {
        let yanked = entry.get("yanked").and_then(Item::as_bool).unwrap_or(false);
        let bare_version = strip_build(version);
        if yanked || (!prereleases && bare_version.contains('-')) {
            continue;
        }
        if best
            .as_deref()
            .is_none_or(|top| release_cmp(&bare_version, top) == Ordering::Greater)
        {
            best = Some(bare_version);
        }
    }
    best.ok_or_else(|| DxError::failure("no usable version"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::Candidate;
    use crate::discover::LookupError;
    use dx_lockfiles::julia;

    const PROJECT: &str = "name = \"app\"\n\n[deps]\nOrderedCollections = \"bac558e1\"\nPreferences = \"21216c6a\"\nJSON = \"682c06a0\"\nDates = \"ade2ca70\"\n";
    const MANIFEST: &str = r#"manifest_format = "2.0"

[[deps.Dates]]
uuid = "ade2ca70"

[[deps.JSON]]
uuid = "682c06a0"
version = "0.21.4"

[[deps.OrderedCollections]]
uuid = "bac558e1"
version = "1.6.0"

[[deps.Preferences]]
uuid = "21216c6a"
version = "1.5.0"

[[deps.Transitive]]
uuid = "00000000"
version = "0.1.0"
"#;

    fn registry(url: &str) -> Result<String, DxError> {
        let name = url
            .strip_prefix(&format!("{DEFAULT_BASE}/"))
            .and_then(|rest| rest.strip_suffix("/Versions.toml"))
            .unwrap_or(url);
        Ok(match name {
            "O/OrderedCollections" => "[\"1.6.0\"]\ngit-tree-sha1 = \"a\"\n\n[\"1.8.1\"]\ngit-tree-sha1 = \"b\"\n\n[\"1.9.0\"]\ngit-tree-sha1 = \"c\"\nyanked = true\n",
            "P/Preferences" => "[\"1.5.0\"]\ngit-tree-sha1 = \"a\"\n\n[\"1.6.0-DEV\"]\ngit-tree-sha1 = \"b\"\n",
            "J/JSON" => "[\"0.21.4\"]\ngit-tree-sha1 = \"a\"\n",
            _ => return Err(DxError::failure(format!("unexpected lookup {name}"))),
        }
        .to_owned())
    }

    fn run(only: &[String], prereleases: bool) -> Findings {
        outdated(
            "julia",
            &[julia::project(PROJECT).expect("project")],
            &[julia::packages(MANIFEST).expect("manifest")],
            Scope::public(only),
            prereleases,
            DEFAULT_BASE,
            &registry,
        )
    }

    #[test]
    fn lists_outdated_direct_packages_and_skips_yanked_and_prerelease() {
        let found = run(&[], false);
        let listed: Vec<_> = found
            .candidates
            .iter()
            .map(|ch| (ch.package.as_str(), ch.current.as_str(), ch.latest.as_str()))
            .collect();
        assert_eq!(listed, [("OrderedCollections", "1.6.0", "1.8.1")]);
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }

    #[test]
    fn binary_wrapper_packages_are_read_from_the_jll_folder() {
        let fetch = |url: &str| match url.strip_prefix(&format!("{DEFAULT_BASE}/jll/O/")) {
            Some("OpenSSL_jll/Versions.toml") => Ok("[\"3.0.1+0\"]\n".to_owned()),
            Some("OpenSSL_jll/Package.toml") => Ok("uuid = \"458c3c95\"\n".to_owned()),
            _ => Err(DxError::failure("HTTP 404")),
        };
        assert_eq!(
            latest_stable("OpenSSL_jll", DEFAULT_BASE, &fetch).expect("version"),
            "3.0.1"
        );
        assert_eq!(
            uuid("OpenSSL_jll", DEFAULT_BASE, &fetch).expect("uuid"),
            "458c3c95"
        );
    }

    #[test]
    fn prereleases_need_the_flag() {
        let only = ["Preferences".to_owned()];
        assert_eq!(run(&only, false).candidates, Vec::<Candidate>::new());
        let found = run(&only, true);
        assert_eq!(found.candidates[0].latest, "1.6.0-DEV");
        assert!(found.candidates[0].prerelease);
    }

    #[test]
    fn a_failed_lookup_is_an_error_not_a_candidate() {
        let found = outdated(
            "julia",
            &[julia::project(PROJECT).expect("project")],
            &[julia::packages(MANIFEST).expect("manifest")],
            Scope::public(&["JSON".to_owned()]),
            false,
            DEFAULT_BASE,
            &|_: &str| Err(DxError::failure("offline")),
        );
        assert_eq!(found.candidates, Vec::<Candidate>::new());
        assert_eq!(found.errors[0].package, "JSON");
    }
}
