use dx_error::DxError;

use super::{Candidate, Fetch, Findings, LookupError, ParseFault, Scope, github_repo, wanted};
use dx_gomod::GoModFile;
use semver::Version;
use serde_json::{Map, Value};

pub const DEFAULT_BASE: &str = "https://proxy.golang.org";

const NO_VERSION: &str = "no stable version";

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
            let incompatible_ok = current.contains("+incompatible");
            let (latest, answer) =
                match newest_of(base, &escaped, incompatible_ok, prereleases, fetch) {
                    Ok(Some(newest)) => newest,
                    Ok(None) => {
                        found.unknown.push(error(NO_VERSION.to_owned()));
                        continue;
                    }
                    Err(reason) => {
                        found.errors.push(error(reason.to_string()));
                        continue;
                    }
                };
            if latest.0 <= current_version {
                continue;
            }
            let info_url = format!("{base}/{escaped}/@v/v{}.info", latest.1);
            let published = match answer.map_or_else(|| info(&info_url, fetch), Ok) {
                Ok(answer) => time(&answer),
                Err(reason) => {
                    found.errors.push(error(reason.to_string()));
                    continue;
                }
            };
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
    newest_of(base, &escaped, false, false, fetch)?
        .map(|((_, text), _)| text)
        .ok_or_else(|| DxError::failure(NO_VERSION))
}

type Release = (Version, String);
type Info = Map<String, Value>;

fn newest_of(
    base: &str,
    escaped: &str,
    incompatible_ok: bool,
    prereleases: bool,
    fetch: &dyn Fetch,
) -> Result<Option<(Release, Option<Info>)>, DxError> {
    let list = fetch.get(&format!("{base}/{escaped}/@v/list"))?;
    if let Some(release) = newest(&list, incompatible_ok, prereleases) {
        return Ok(Some((release, None)));
    }
    let url = format!("{base}/{escaped}/@latest");
    let answer = info(&url, fetch)?;
    let text = answer
        .get("Version")
        .and_then(Value::as_str)
        .map(|version| version.trim_start_matches('v'))
        .ok_or_else(|| DxError::failure(format!("no version in {url}")))?;
    let version = Version::parse(text).map_err(|error| DxError::failure(error.to_string()))?;
    let stable = prereleases || version.pre.is_empty() || pseudo_hash(text).is_some();
    if !stable || (text.ends_with("+incompatible") && !incompatible_ok) {
        return Ok(None);
    }
    let release = (version, text.to_owned());
    Ok(Some((release, Some(answer))))
}

fn info(url: &str, fetch: &dyn Fetch) -> Result<Info, DxError> {
    serde_json::from_str(&fetch.get(url)?)
        .map_err(|error| DxError::failure(format!("invalid answer from {url}: {error}")))
}

fn time(answer: &Info) -> Option<String> {
    answer
        .get("Time")
        .and_then(Value::as_str)
        .map(str::to_owned)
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
    let tag = |version: &str| {
        pseudo_hash(version).map_or_else(
            || format!("{prefix}v{}", version.trim_end_matches("+incompatible")),
            str::to_owned,
        )
    };
    Some((repo, (tag(current), tag(latest))))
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
    let (_, stamp) = rest.rsplit_once(['-', '.'])?;
    let ok = stamp.len() == 14
        && stamp.bytes().all(|second| second.is_ascii_digit())
        && hash.len() == 12
        && hash.bytes().all(|second| second.is_ascii_hexdigit());
    ok.then_some(hash)
}

fn newest(body: &str, incompatible_ok: bool, prereleases: bool) -> Option<Release> {
    let mut best: Option<Release> = None;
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
    best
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
            "github.com/fresh/lib/@v/v1.3.0-beta.info" => "{}",
            "github.com/old/inc/@v/list" => "v2.0.0+incompatible\nv2.1.0+incompatible\n",
            "github.com/old/inc/@v/v2.1.0+incompatible.info" => {
                r#"{"Version":"v2.1.0+incompatible"}"#
            }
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
    fn an_answer_with_no_time_leaves_the_publish_time_empty() {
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

    fn untagged(list: &str, latest: &str) -> Findings {
        outdated(
            "go",
            &[manifest(
                "module m\n\nrequire golang.org/x/exp v0.0.0-20240101120000-aaaaaaaaaaaa\n",
            )
            .expect("go.mod")],
            Scope::public(&[]),
            false,
            DEFAULT_BASE,
            &|url: &str| {
                if url.ends_with("/@v/list") {
                    Ok(list.to_owned())
                } else if url.ends_with("/@latest") {
                    Ok(latest.to_owned())
                } else {
                    Err(DxError::failure("HTTP 404"))
                }
            },
        )
    }

    #[test]
    fn a_module_with_no_tags_is_compared_with_the_latest_query() {
        let found = untagged(
            "",
            r#"{"Version":"v0.0.0-20250101120000-bbbbbbbbbbbb","Time":"2025-01-01T12:00:00Z"}"#,
        );
        assert_eq!(found.errors, Vec::<LookupError>::new());
        assert_eq!(
            found.candidates[0].latest,
            "0.0.0-20250101120000-bbbbbbbbbbbb"
        );
        assert_eq!(
            found.candidates[0].published.as_deref(),
            Some("2025-01-01T12:00:00Z")
        );
    }

    #[test]
    fn a_module_with_only_prerelease_tags_is_unknown_not_an_error() {
        let found = untagged("v1.0.0-rc.1\n", r#"{"Version":"v1.0.0-rc.1"}"#);
        assert_eq!(found.candidates, Vec::<Candidate>::new());
        assert_eq!(found.errors, Vec::<LookupError>::new());
        assert_eq!(found.unknown[0].package, "golang.org/x/exp");
    }

    #[test]
    fn a_failed_or_unreadable_info_answer_is_an_error_not_an_undated_update() {
        for info in [Err("HTTP 503"), Ok("<html>")] {
            let found = outdated(
                "go",
                &[manifest(GO_MOD).expect("go.mod")],
                Scope::public(&["github.com/Foo/bar".to_owned()]),
                false,
                DEFAULT_BASE,
                &|url: &str| {
                    if url.contains("/@v/v") {
                        info.map(str::to_owned).map_err(DxError::failure)
                    } else {
                        proxy(url)
                    }
                },
            );
            assert_eq!(found.candidates, Vec::<Candidate>::new(), "{info:?}");
            assert_eq!(found.errors[0].package, "github.com/Foo/bar", "{info:?}");
        }
    }

    #[test]
    fn adding_a_module_with_no_tags_takes_the_latest_query() {
        let version = latest_stable("golang.org/x/exp", DEFAULT_BASE, &|url: &str| {
            Ok(if url.ends_with("/@latest") {
                r#"{"Version":"v0.0.0-20250101120000-bbbbbbbbbbbb"}"#.to_owned()
            } else {
                String::new()
            })
        });
        assert_eq!(
            version.expect("version"),
            "0.0.0-20250101120000-bbbbbbbbbbbb"
        );
    }

    #[test]
    fn the_package_filter_limits_lookups() {
        let found = run(&["github.com/Foo/bar".to_owned()]);
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }
}
