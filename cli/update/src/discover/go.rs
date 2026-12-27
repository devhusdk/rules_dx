use dx_error::DxError;

use super::{Candidate, Fetch, Findings, LookupError, ParseFault, Scope, github_repo, wanted};
use dx_gomod::GoModFile;
use semver::Version;
use serde_json::Value;

pub const DEFAULT_BASE: &str = "https://proxy.golang.org";

#[inline]
pub fn manifest(text: &str) -> Result<GoModFile, ParseFault> {
    dx_gomod::parse_mod(text).map_err(|message| ParseFault {
        line: None,
        message,
    })
}

#[inline]
pub fn outdated(
    set: &str,
    go_mods: &[GoModFile],
    scope: Scope<'_>,
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let mut found = Findings::default();
    for file in go_mods {
        for requirement in &file.require {
            let module = requirement.module.as_str();
            if requirement.indirect
                || file.replacement_for(module, &requirement.version).is_some()
                || !wanted(scope.only, module)
                || !scope.may_look_up(set, module, &mut found)
            {
                continue;
            }
            let error = |reason: String| LookupError {
                location: None,
                set: set.to_owned(),
                package: module.to_owned(),
                reason,
            };
            let current = requirement.version.trim_start_matches('v');
            let Ok(current_version) = Version::parse(current) else {
                found
                    .errors
                    .push(error(format!("invalid version {}", requirement.version)));
                continue;
            };
            let escaped = dx_gomod::proxy_escape(module);
            let latest = match fetch
                .get(&format!("{base}/{escaped}/@v/list"))
                .and_then(|body| newest(&body, current.contains("+incompatible"), prereleases))
            {
                Ok(latest) => latest,
                Err(reason) => {
                    found.errors.push(error(reason.to_string()));
                    continue;
                }
            };
            if latest.0 <= current_version {
                continue;
            }
            let published = fetch
                .get(&format!("{base}/{escaped}/@v/v{}.info", latest.1))
                .ok()
                .and_then(|body| serde_json::from_str::<Value>(&body).ok())
                .and_then(|info| info.get("Time").and_then(Value::as_str).map(str::to_owned));
            let (repo, tags) = tags(module, current, &latest.1)
                .map_or((None, None), |(repo, tags)| (Some(repo), Some(tags)));
            found.candidates.push(Candidate {
                set: set.to_owned(),
                package: module.to_owned(),
                current: current.to_owned(),
                latest: latest.1,
                published,
                prerelease: !latest.0.pre.is_empty(),
                repo,
                tags,
            });
        }
    }
    found
}

#[inline]
pub fn latest_stable(module: &str, base: &str, fetch: &dyn Fetch) -> Result<String, DxError> {
    let escaped = dx_gomod::proxy_escape(module);
    let body = fetch.get(&format!("{base}/{escaped}/@v/list"))?;
    newest(&body, false, false).map(|(_, text)| text)
}

fn tags(module: &str, current: &str, latest: &str) -> Option<(String, (String, String))> {
    let rest = module.strip_prefix("github.com/")?;
    let repo = github_repo(module)?;
    let mut parts: Vec<&str> = rest.split('/').skip(2).collect();
    if parts.last().is_some_and(|last| is_major_suffix(last)) {
        parts.truncate(parts.len().saturating_sub(1));
    }
    let prefix = if parts.is_empty() {
        String::new()
    } else {
        format!("{}/", parts.join("/"))
    };
    let strip = |version: &str| version.trim_end_matches("+incompatible").to_owned();
    let old =
        pseudo_hash(current).map_or_else(|| format!("{prefix}v{}", strip(current)), str::to_owned);
    Some((repo, (old, format!("{prefix}v{}", strip(latest)))))
}

fn is_major_suffix(part: &str) -> bool {
    part.strip_prefix('v').is_some_and(|num| {
        !num.is_empty()
            && num.bytes().all(|second| second.is_ascii_digit())
            && num != "0"
            && num != "1"
    })
}

fn pseudo_hash(version: &str) -> Option<&str> {
    let (rest, hash) = version.rsplit_once('-')?;
    let (_, stamp) = rest.rsplit_once('-')?;
    let ok = stamp.len() == 14
        && stamp.bytes().all(|second| second.is_ascii_digit())
        && hash.len() == 12
        && hash.bytes().all(|second| second.is_ascii_hexdigit());
    ok.then_some(hash)
}

fn newest(
    body: &str,
    incompatible_ok: bool,
    prereleases: bool,
) -> Result<(Version, String), DxError> {
    let mut best: Option<(Version, String)> = None;
    for line in body.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let text = line.trim_start_matches('v');
        let Ok(version) = Version::parse(text) else {
            continue;
        };
        if (!prereleases && !version.pre.is_empty())
            || (text.ends_with("+incompatible") && !incompatible_ok)
        {
            continue;
        }
        if best.as_ref().is_none_or(|second| version > second.0) {
            best = Some((version, text.to_owned()));
        }
    }
    best.ok_or_else(|| DxError::failure("no stable version"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GO_MOD: &str = "module example.com/app\n\ngo 1.22\n\nrequire (\n\tgithub.com/Foo/bar v1.0.0\n\tgithub.com/fresh/lib v1.2.0\n\tgithub.com/ind/lib v1.0.0 // indirect\n\tgithub.com/repl/lib v1.0.0\n\tgithub.com/gone/lib v1.0.0\n\tgithub.com/old/inc v2.0.0+incompatible\n)\n\nreplace github.com/repl/lib => ../repl\n";

    fn proxy(url: &str) -> Result<String, DxError> {
        let path = url.strip_prefix("https://proxy.golang.org/").unwrap_or(url);
        let body = match path {
            "github.com/!foo/bar/@v/list" => "v1.0.0\nv1.1.0\nv1.2.0-rc.1\nv2.0.0+incompatible\n",
            "github.com/!foo/bar/@v/v1.1.0.info" => {
                r#"{"Version":"v1.1.0","Time":"2026-02-03T00:00:00Z"}"#
            }
            "github.com/fresh/lib/@v/list" => "v1.2.0\nv1.3.0-beta\n",
            "github.com/old/inc/@v/list" => "v2.0.0+incompatible\nv2.1.0+incompatible\n",
            _ => return Err(DxError::failure("HTTP 404")),
        };
        Ok(body.to_owned())
    }

    fn run(only: &[String]) -> Findings {
        outdated(
            "go",
            &[manifest(GO_MOD).expect("go.mod")],
            Scope::public(only),
            false,
            DEFAULT_BASE,
            &proxy,
        )
    }

    #[test]
    fn prereleases_on_lists_the_newest_prerelease() {
        let found = outdated(
            "go",
            &[manifest(GO_MOD).expect("go.mod")],
            Scope::public(&["github.com/fresh/lib".to_owned()]),
            true,
            DEFAULT_BASE,
            &proxy,
        );
        assert_eq!(found.candidates[0].latest, "1.3.0-beta");
        assert!(found.candidates[0].prerelease);
    }

    #[test]
    fn the_newest_stable_version_is_listed_with_its_publish_time() {
        let found = run(&[]);
        assert_eq!(
            found
                .candidates
                .iter()
                .find(|cand| cand.package == "github.com/Foo/bar"),
            Some(&Candidate {
                set: "go".into(),
                package: "github.com/Foo/bar".into(),
                current: "1.0.0".into(),
                latest: "1.1.0".into(),
                published: Some("2026-02-03T00:00:00Z".into()),
                prerelease: false,
                repo: Some("Foo/bar".into()),
                tags: Some(("v1.0.0".into(), "v1.1.0".into())),
            })
        );
    }

    #[test]
    fn tags_follow_the_module_path() {
        let token =
            |module, ch, left| tags(module, ch, left).map(|(right, tok)| (right, tok.0, tok.1));
        let text = |right: &str, first: &str, second: &str| {
            Some((right.to_owned(), first.to_owned(), second.to_owned()))
        };
        assert_eq!(
            token("github.com/o/r/v2", "2.0.0", "2.1.0"),
            text("o/r", "v2.0.0", "v2.1.0")
        );
        assert_eq!(
            token("github.com/o/r/sub", "1.0.0", "1.1.0"),
            text("o/r", "sub/v1.0.0", "sub/v1.1.0")
        );
        assert_eq!(
            token("github.com/o/r/sub/v3", "3.0.0", "3.1.0"),
            text("o/r", "sub/v3.0.0", "sub/v3.1.0")
        );
        assert_eq!(
            token("github.com/o/r", "2.0.0+incompatible", "2.1.0+incompatible"),
            text("o/r", "v2.0.0", "v2.1.0")
        );
        assert_eq!(
            token(
                "github.com/o/r",
                "0.0.0-20240101120000-abcdef123456",
                "1.0.0"
            ),
            text("o/r", "abcdef123456", "v1.0.0")
        );
        assert_eq!(
            token("github.com/o/r", "1.0.0-20240101120000-xyz", "1.0.1"),
            text("o/r", "v1.0.0-20240101120000-xyz", "v1.0.1")
        );
        assert_eq!(token("golang.org/x/net", "1.0.0", "1.1.0"), None);
    }

    #[test]
    fn prereleases_and_current_modules_are_not_listed() {
        let found = run(&[]);
        assert!(
            !found
                .candidates
                .iter()
                .any(|cand| cand.package.contains("fresh"))
        );
    }

    #[test]
    fn incompatible_versions_count_only_when_already_in_use() {
        let found = run(&[]);
        let inc = found
            .candidates
            .iter()
            .find(|cand| cand.package.contains("inc"));
        assert_eq!(
            inc.map(|cand| cand.latest.as_str()),
            Some("2.1.0+incompatible")
        );
        let bar = found
            .candidates
            .iter()
            .find(|cand| cand.package.contains("bar"));
        assert_eq!(bar.map(|cand| cand.latest.as_str()), Some("1.1.0"));
    }

    #[test]
    fn indirect_and_replaced_modules_are_skipped() {
        let found = run(&[]);
        let all: Vec<_> = found
            .candidates
            .iter()
            .map(|cand| cand.package.as_str())
            .chain(found.errors.iter().map(|error| error.package.as_str()))
            .collect();
        assert!(!all.contains(&"github.com/ind/lib"));
        assert!(!all.contains(&"github.com/repl/lib"));
    }

    #[test]
    fn failed_lookups_are_errors() {
        let found = run(&[]);
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].package, "github.com/gone/lib");
    }

    #[test]
    fn a_missing_info_file_leaves_the_publish_time_empty() {
        let found = outdated(
            "go",
            &[manifest(GO_MOD).expect("go.mod")],
            Scope::public(&["github.com/old/inc".to_owned()]),
            false,
            DEFAULT_BASE,
            &proxy,
        );
        assert_eq!(found.candidates[0].published, None);
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }

    #[test]
    fn the_package_filter_limits_lookups() {
        let found = run(&["github.com/Foo/bar".to_owned()]);
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }
}
