use crate::{HEX_REPOSITORY, is_assets};
use dx_lock::Package;
use dx_lockfiles::beam_terms::{Term, elixir, option};
use dx_manifest::Manifest;
use dx_semver::Version;

const ASKED: [&str; 4] = ["branch", "ref", "sparse", "tag"];

const GITHUB_SCHEMES: [&str; 4] = ["https", "http", "git", "ssh"];

const SOURCES: [&str; 13] = [
    "app",
    "branch",
    "compile",
    "git",
    "github",
    "hex",
    "in_umbrella",
    "organization",
    "path",
    "ref",
    "repo",
    "sparse",
    "tag",
];

const UMBRELLA: &str = "apps_path";

pub(crate) fn unmet(
    manifest: &str,
    entries: &[(Term, Term)],
    packages: &[Package],
) -> Option<String> {
    match dx_code_manifests::format_of("hex").map(|format| format.read(manifest)) {
        Some(Ok(read)) => read
            .dependencies
            .iter()
            .find_map(|dependency| {
                unmet_dependency(
                    &dependency.name,
                    &dependency.requirement,
                    &dependency.options,
                    entries,
                    packages,
                )
            })
            .or_else(|| {
                if manifest.contains(UMBRELLA) {
                    return None;
                }
                unused(&read, entries, packages)
            }),
        Some(Err(error)) => Some(format!("its requirements could not be read: {error}")),
        None => Some("no format reads its requirements".to_owned()),
    }
}

fn unused(read: &Manifest, entries: &[(Term, Term)], packages: &[Package]) -> Option<String> {
    let mut needed: Vec<&str> = Vec::new();
    for dependency in &read.dependencies {
        if is_local(&sources(&dependency.options).ok()?) {
            return None;
        }
        needed.extend(
            entries
                .iter()
                .zip(packages)
                .filter(|&((key, _), _)| key.text() == Some(dependency.name.as_str()))
                .map(|(_, package)| package.name.as_str()),
        );
    }
    let mut unread: Vec<&Package> = packages.iter().collect();
    while let Some(name) = needed.pop() {
        unread.retain(|package| {
            let is_needed = package.name == name;
            if is_needed {
                needed.extend(package.deps.iter().map(String::as_str));
            }
            !is_needed
        });
    }
    let package = unread.first()?;
    Some(format!("{} is locked, but nothing needs it", package.name))
}

fn set<'term>(options: &'term [Term], key: &str) -> Option<&'term str> {
    option(options, key)
        .and_then(Term::text)
        .filter(|value| !matches!(*value, "nil" | "false"))
}

fn is_local(options: &[Term]) -> bool {
    set(options, "path").is_some() || set(options, "in_umbrella").is_some()
}

fn unmet_dependency(
    name: &str,
    requirement: &str,
    written: &[String],
    entries: &[(Term, Term)],
    packages: &[Package],
) -> Option<String> {
    let options = match sources(written) {
        Ok(options) => options,
        Err(code) => return Some(format!("{name} sets `{code}`, which could not be read")),
    };
    if is_local(&options) {
        return None;
    }
    let set = |key: &str| set(&options, key);
    let Some(entry) = entries
        .iter()
        .find(|(key, _)| key.text() == Some(name))
        .and_then(|(_, entry)| entry.items())
    else {
        return Some(format!("{name} is not locked"));
    };
    let field = |index: usize| entry.get(index).and_then(Term::text);
    let url = set("github")
        .map(|repository| format!("https://github.com/{repository}"))
        .or_else(|| set("git").map(str::to_owned));
    if let Some(url) = url {
        let locked = entry.get(3).and_then(Term::items).unwrap_or_default();
        let is_same = field(0) == Some("git")
            && github_repository(&url)
                .is_some_and(|asked| field(1).and_then(github_repository) == Some(asked))
            && ASKED
                .iter()
                .all(|key| set(key) == option(locked, key).and_then(Term::text));
        if !is_same {
            return Some(format!("{name} is locked from another git source"));
        }
        let is_off = |key: &str| option(&options, key).and_then(Term::text) == Some("false");
        let locked_assets = packages
            .iter()
            .any(|package| package.name == name && is_assets(package));
        if locked_assets != (is_off("app") && is_off("compile")) {
            return Some(format!(
                "{name} is locked with other `app` and `compile` options"
            ));
        }
        return (!requirement.is_empty())
            .then(|| format!("the version of the git package {name} is not in the lock"));
    }
    if field(0) != Some("hex")
        || field(1) != Some(set("hex").unwrap_or(name))
        || set("organization").is_some()
        || set("repo").is_some_and(|repository| repository != HEX_REPOSITORY)
    {
        return Some(format!("{name} is locked from another source"));
    }
    let version = field(2).unwrap_or_default();
    match meets(requirement, version) {
        Some(true) => None,
        Some(false) => Some(format!("{name} {version} does not meet \"{requirement}\"")),
        None => Some(format!(
            "the requirement \"{requirement}\" of {name} could not be read"
        )),
    }
}

fn sources(written: &[String]) -> Result<Vec<Term>, &str> {
    let mut found = Vec::new();
    for code in written {
        let key = code.split(':').next().unwrap_or_default().trim_matches('"');
        if !SOURCES.contains(&key) {
            continue;
        }
        match elixir(&format!("[{code}]")) {
            Ok(Term::List(options)) if options.iter().all(is_text_option) => found.extend(options),
            _ => return Err(code),
        }
    }
    Ok(found)
}

fn is_text_option(entry: &Term) -> bool {
    entry
        .items()
        .and_then(|pair| pair.get(1))
        .and_then(Term::text)
        .is_some()
}

fn github_repository(url: &str) -> Option<&str> {
    let path = url.strip_prefix("git@github.com:").or_else(|| {
        let (scheme, rest) = url.split_once("://")?;
        GITHUB_SCHEMES
            .contains(&scheme)
            .then(|| rest.strip_prefix("git@").unwrap_or(rest))?
            .strip_prefix("github.com/")
    })?;
    let path = path.strip_suffix('/').unwrap_or(path);
    Some(path.strip_suffix(".git").unwrap_or(path))
}

fn meets(requirement: &str, version: &str) -> Option<bool> {
    let locked = Version::parse(version).ok()?;
    if requirement.is_empty() {
        return Some(true);
    }
    let mut any = false;
    let mut all = true;
    let mut has_or = false;
    let mut comparison = String::new();
    for word in requirement.split_whitespace().chain(["or"]) {
        if !matches!(word, "and" | "or") {
            comparison.push_str(word);
            comparison.push(' ');
            continue;
        }
        all &= compares(comparison.trim_end(), &locked)?;
        comparison.clear();
        if word == "or" {
            any |= all;
            all = true;
            has_or = true;
        } else if has_or {
            return None;
        }
    }
    Some(any)
}

fn compares(comparison: &str, locked: &Version) -> Option<bool> {
    let (operator, version) = ["~>", ">=", "<=", "==", "!=", ">", "<"]
        .into_iter()
        .find_map(|operator| Some((operator, comparison.strip_prefix(operator)?.trim_start())))
        .unwrap_or(("==", comparison));
    if !version.starts_with(|ch: char| ch.is_ascii_digit()) {
        return None;
    }
    let asked = Version::parse(version).ok()?;
    let parts = asked.parts();
    if parts != 3 && (operator != "~>" || parts != 2) {
        return None;
    }
    Some(match operator {
        "~>" => *locked >= asked && locked.same_prefix(&asked, parts.saturating_sub(1)),
        ">=" => *locked >= asked,
        "<=" => *locked <= asked,
        "!=" => *locked != asked,
        ">" => *locked > asked,
        "<" => *locked < asked,
        _ => *locked == asked,
    })
}

#[cfg(test)]
mod tests {
    use super::{meets, unmet};
    use dx_lockfiles::beam_terms::{Term, elixir};

    #[test]
    fn a_requirement_reads_as_mix_reads_it() {
        for (requirement, version, want) in [
            ("", "1.4.5", Some(true)),
            ("== 1.4.1", "1.4.5", Some(false)),
            ("1.4.5", "1.4.5", Some(true)),
            ("!= 1.4.5", "1.4.5", Some(false)),
            ("~> 1.4.0", "1.4.5", Some(true)),
            ("~>1.4", "1.10.0", Some(true)),
            ("~> 1.4", "2.0.0", Some(false)),
            ("~> 1.4.6", "1.4.5", Some(false)),
            ("~> 1.4.0", "1.5.0", Some(false)),
            ("~> 2.0", "2.0.0-rc.1", Some(false)),
            ("~> 2.0-rc", "2.0.0-rc.1", Some(true)),
            (">= 1.0.0 and < 2.0.0", "1.4.5", Some(true)),
            (">= 1.0.0 and < 1.4.5", "1.4.5", Some(false)),
            ("> 1.4.5", "1.4.5", Some(false)),
            ("<= 1.4.5", "1.4.5", Some(true)),
            ("~> 0.9 or ~> 1.0", "1.4.5", Some(true)),
            ("~> 0.9 or ~> 2.0", "1.4.5", Some(false)),
            ("> 1.0.0 and < 1.2.0 or == 1.4.5", "1.4.5", Some(true)),
            ("== 1.4.5 or > 1.0.0 and < 1.2.0", "1.4.5", None),
            ("~> 1", "1.4.5", None),
            (">= 1.0", "1.4.5", None),
            (">= 1.0.0 < 2.0.0", "1.4.5", None),
            (">= 1.0.0 and", "1.4.5", None),
            ("latest", "1.4.5", None),
            ("~> 1.4", "latest", None),
        ] {
            assert_eq!(meets(requirement, version), want, "{requirement} {version}");
        }
    }

    #[test]
    fn a_dependency_is_met_only_by_an_entry_of_its_own_source() {
        let Ok(Term::Map(entries)) = elixir(
            r#"%{
  "jason": {:hex, :jason, "1.4.5", "", [:mix], [], "hexpm", ""},
  "json": {:hex, :jason, "1.4.5", "", [:mix], [], "hexpm", ""},
  "ranch": {:git, "https://github.com/ninenines/ranch.git", "c0", [tag: "2.1.0"]},
}"#,
        ) else {
            panic!("the lock is a map");
        };
        for (dependency, want) in [
            (r#"{:jason, "~> 1.4"}"#, None),
            (
                r#"{:jason, "~> 1.4", only: [:dev, :test], runtime: false}"#,
                None,
            ),
            (r#"{:jason, "~> 1.4", repo: "hexpm"}"#, None),
            (r#"{:json, "~> 1.4", hex: :jason}"#, None),
            (r#"{:local, path: "../local"}"#, None),
            ("{:sibling, in_umbrella: true}", None),
            (r#"{:ranch, github: "ninenines/ranch", tag: "2.1.0"}"#, None),
            (
                r#"{:ranch, git: "git@github.com:ninenines/ranch.git", tag: "2.1.0"}"#,
                None,
            ),
            (
                r#"{:jason, "== 1.4.1"}"#,
                Some("jason 1.4.5 does not meet \"== 1.4.1\""),
            ),
            (r#"{:decimal, "~> 2.0"}"#, Some("decimal is not locked")),
            (
                r#"{:jason, "~> one"}"#,
                Some("the requirement \"~> one\" of jason could not be read"),
            ),
            (
                r#"{:json, "~> 1.4"}"#,
                Some("json is locked from another source"),
            ),
            (
                r#"{:jason, "~> 1.4", organization: "acme"}"#,
                Some("jason is locked from another source"),
            ),
            (
                r#"{:ranch, "~> 2.1"}"#,
                Some("ranch is locked from another source"),
            ),
            (
                r#"{:jason, github: "michalmuskala/jason"}"#,
                Some("jason is locked from another git source"),
            ),
            (
                r#"{:ranch, github: "ninenines/ranch", tag: "2.2.0"}"#,
                Some("ranch is locked from another git source"),
            ),
            (
                r#"{:ranch, github: "ninenines/ranch"}"#,
                Some("ranch is locked from another git source"),
            ),
            (
                r#"{:ranch, github: "fork/ranch", tag: "2.1.0"}"#,
                Some("ranch is locked from another git source"),
            ),
            (
                r#"{:ranch, "~> 2.1", github: "ninenines/ranch", tag: "2.1.0"}"#,
                Some("the version of the git package ranch is not in the lock"),
            ),
        ] {
            let manifest = format!(
                "defmodule A.MixProject do\n  use Mix.Project\n\n  def project, do: [app: :a, version: \"0.1.0\", deps: [{dependency}]]\nend\n"
            );
            assert_eq!(
                unmet(&manifest, &entries, &[]).as_deref(),
                want,
                "{dependency}"
            );
        }
    }

    #[test]
    fn a_manifest_that_is_code_is_not_met() {
        let reason = unmet("deps = read()\n", &[], &[]).expect("not met");
        assert!(
            reason.starts_with("its requirements could not be read: "),
            "{reason}"
        );
    }
}
