use dx_error::DxError;
use dx_lockfiles::paket;

use super::{Fetch, Findings, Latest, Scope, compare_declared, release_cmp, semver_cmp};
use core::cmp::Ordering;
use serde_json::Value;

pub const DEFAULT_BASE: &str = "https://api.nuget.org/v3-flatcontainer";

#[inline]
pub fn outdated(
    set: &str,
    files: &[String],
    scope: Scope<'_>,
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let declared = files
        .iter()
        .flat_map(|text| text.lines())
        .filter_map(declaration);
    compare_declared(set, declared, scope, release_cmp, |id| {
        let url = format!("{base}/{}/index.json", id.to_ascii_lowercase());
        let latest = fetch
            .get(&url)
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
    let body = fetch.get(&format!("{base}/{}/index.json", name.to_ascii_lowercase()))?;
    newest(&body, false)
}

fn declaration(line: &str) -> Option<(String, String)> {
    let tokens = paket::words(line);
    let [(_, _, kind), (_, _, id), ref rest @ ..] = *tokens.as_slice() else {
        return None;
    };
    if !kind.eq_ignore_ascii_case("nuget") {
        return None;
    }
    let mut best: Option<&str> = None;
    for entry in rest {
        let token = entry.2;
        if token.contains(':') {
            break;
        }
        let literal = token.trim_start_matches(['>', '<', '=', '~', '@']);
        if literal.starts_with(|ch: char| ch.is_ascii_digit())
            && best.is_none_or(|second| semver_cmp(literal, second) == Ordering::Greater)
        {
            best = Some(literal);
        }
    }
    best.map(|current| ((*id).to_owned(), current.to_owned()))
}

fn newest(body: &str, prereleases: bool) -> Result<String, DxError> {
    let json: Value =
        serde_json::from_str(body).map_err(|error| DxError::failure(error.to_string()))?;
    json.get("versions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|value| {
            (prereleases || !value.contains('-'))
                && value.starts_with(|ch: char| ch.is_ascii_digit())
        })
        .max_by(|first, second| release_cmp(first, second))
        .map(str::to_owned)
        .ok_or_else(|| DxError::failure("no stable version"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::Candidate;
    use core::cell::RefCell;

    const PAKET: &str = "source https://api.nuget.org/v3/index.json\nnuget Newtonsoft.Json ~> 12.0 >= 11.0.1\nnuget Fresh 2.0.0\nnuget Gone 1.0.0\nnuget Unversioned\ngithub owner/repo\n# nuget Commented 1.0\n";

    fn feed(url: &str) -> Result<String, DxError> {
        let path = url
            .strip_prefix("https://api.nuget.org/v3-flatcontainer/")
            .unwrap_or(url);
        Ok(match path {
            "newtonsoft.json/index.json" => {
                r#"{"versions":["12.0.1","13.0.1","13.0.3","14.0.0-beta1"]}"#
            }
            "fresh/index.json" => r#"{"versions":["2.0.0","2.1.0-rc.1"]}"#,
            _ => return Err(DxError::failure("HTTP 404")),
        }
        .to_owned())
    }

    fn run(only: &[String]) -> Findings {
        outdated(
            "nuget",
            &[PAKET.to_owned()],
            Scope::public(only),
            false,
            DEFAULT_BASE,
            &feed,
        )
    }

    #[test]
    fn prereleases_on_lists_the_newest_prerelease() {
        let only = ["Fresh".to_owned()];
        let found = outdated(
            "nuget",
            &[PAKET.to_owned()],
            Scope::public(&only),
            true,
            DEFAULT_BASE,
            &feed,
        );
        assert_eq!(found.candidates[0].latest, "2.1.0-rc.1");
        assert!(found.candidates[0].prerelease);
    }

    #[test]
    fn the_newest_stable_version_is_listed_against_the_highest_literal() {
        let found = run(&[]);
        assert_eq!(
            found.candidates,
            [Candidate {
                current: "12.0".into(),
                latest: "13.0.3".into(),
                package: "Newtonsoft.Json".into(),
                prerelease: false,
                published: None,
                repo: None,
                set: "nuget".into(),
                tags: None,
            }]
        );
    }

    #[test]
    fn the_highest_literal_pads_short_versions_and_ranks_prereleases_below_releases() {
        let current = |line: &str| declaration(line).map(|(_, version)| version);
        assert_eq!(current("nuget Foo >= 1.2 < 1.2.0").as_deref(), Some("1.2"));
        assert_eq!(
            current("nuget Foo >= 1.2.3-rc1 < 1.2.3").as_deref(),
            Some("1.2.3")
        );
        assert_eq!(
            current("nuget Foo >= 1.2.3 < 1.2.3-rc1").as_deref(),
            Some("1.2.3")
        );
    }

    #[test]
    fn failed_lookups_are_errors() {
        let found = run(&[]);
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].package, "Gone");
    }

    #[test]
    fn the_package_filter_limits_lookups() {
        let found = run(&["Fresh".to_owned()]);
        assert!(found.candidates.is_empty() && found.errors.is_empty());
    }

    #[test]
    fn the_id_is_lowercased_in_the_url() {
        let seen = RefCell::new(Vec::new());
        drop(outdated(
            "nuget",
            &[PAKET.to_owned()],
            Scope::public(&["Gone".to_owned()]),
            false,
            "https://n",
            &|url: &str| {
                seen.borrow_mut().push(url.to_owned());
                Err(DxError::failure("HTTP 404"))
            },
        ));
        assert_eq!(seen.into_inner(), ["https://n/gone/index.json"]);
    }
}
