use alloc::collections::BTreeMap;

use dx_import::code::{Left, Package, Project};
use dx_lock::Error;

pub(crate) const LOCK: &str = "paket.lock";
const MAIN: &str = "main";
const FILES: &[&str] = &["gist", "git", "github", "http"];
const TOOLS: &[&str] = &["clitool", "dotnet-tool"];
const SETTINGS: &[&str] = &[
    "cache",
    "content",
    "condition",
    "copy_content_to_output_dir",
    "copy_local",
    "external_lock",
    "framework",
    "frameworks",
    "generate_load_scripts",
    "import_targets",
    "license_download",
    "load_scripts",
    "lowest_matching",
    "nuget_config",
    "redirects",
    "references",
    "restriction",
    "simplify",
    "specific_version",
    "storage",
    "strategy",
    "version",
];

pub(crate) struct Paket {
    pub(crate) project: Project,
    pub(crate) sources: Vec<(u32, String)>,
}

pub(crate) fn read(dependencies: &str, lock: &str) -> Result<Paket, Error> {
    let locked = locked(lock)?;
    let mut paket = Paket {
        project: Project::default(),
        sources: Vec::new(),
    };
    let mut group = MAIN.to_owned();
    let mut in_block_comment = false;
    for (number, line) in (1u32..).zip(dependencies.trim_start_matches('\u{feff}').lines()) {
        let body = line.trim();
        if in_block_comment || body.starts_with("/*") {
            in_block_comment = !body.ends_with("*/");
            continue;
        }
        let words = words(body);
        let [key, rest @ ..] = words.as_slice() else {
            continue;
        };
        let keyword = key.to_ascii_lowercase();
        let failed = |problem: &str| Error::new(format!("line {number}: {problem}"));
        let named = || {
            rest.first()
                .map(|name| name.trim_matches('"').to_owned())
                .filter(|name| !name.is_empty())
                .ok_or_else(|| failed(&format!("{keyword} without a name")))
        };
        if keyword == "group" {
            group = named()?.to_ascii_lowercase();
        } else if keyword == "source" {
            paket.sources.push((number, named()?));
        } else if keyword == "nuget" || TOOLS.contains(&keyword.as_str()) {
            let name = named()?;
            let version = locked
                .get(&(group.clone(), name.to_ascii_lowercase()))
                .ok_or_else(|| {
                    failed(&format!(
                        "{LOCK} has no version of {name}; run `paket install` first"
                    ))
                })?;
            paket.project.packages.push(Package {
                line: Some(number),
                name,
                requirement: version.clone(),
                ..Package::default()
            });
        } else if FILES.contains(&keyword.as_str()) {
            paket.project.unmoved.push(Left {
                line: Some(number),
                next: "copy the files into your repository, or fetch them with a Bazel repository rule"
                    .to_owned(),
                what: format!("{keyword} {}", named()?),
            });
        } else if !SETTINGS.contains(&keyword.trim_end_matches(':')) {
            return Err(failed(&format!("cannot read {body:?}")));
        }
    }
    Ok(paket)
}

fn words(body: &str) -> Vec<&str> {
    body.split_whitespace()
        .take_while(|word| !word.starts_with('#') && !word.starts_with("//"))
        .collect()
}

fn locked(text: &str) -> Result<BTreeMap<(String, String), String>, Error> {
    let mut found = BTreeMap::new();
    let mut group = MAIN.to_owned();
    let mut is_nuget = false;
    for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let body = line.trim();
        let indent = line.len().saturating_sub(line.trim_start().len());
        if indent == 0 {
            is_nuget = body == "NUGET";
            if let Some(name) = body.strip_prefix("GROUP ") {
                group = name.trim().to_ascii_lowercase();
            }
        } else if is_nuget && indent == 4 {
            let entry = body
                .split_once(" (")
                .and_then(|(name, rest)| Some((name, rest.split_once(')')?.0)))
                .filter(|(name, version)| !name.is_empty() && !version.is_empty())
                .ok_or_else(|| {
                    Error::new(format!(
                        "{LOCK}: line {}: cannot read {body:?}",
                        index.saturating_add(1)
                    ))
                })?;
            found.extend([(
                (group.clone(), entry.0.to_ascii_lowercase()),
                entry.1.to_owned(),
            )]);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCK_TEXT: &str = "\
STORAGE: NONE
NUGET
  remote: https://api.nuget.org/v3/index.json
    A.Core (1.2)
      Deep (>= 1.0)
    Deep (1.1) - restriction: >= net6.0
GITHUB
  remote: o/r
    src/x.fs (0341a2e)

GROUP Build
NUGET
  remote: https://api.nuget.org/v3/index.json
    A.Core (1.3)
    fake (6.0)
";

    #[test]
    fn direct_packages_take_the_version_of_their_group_in_the_lock() {
        let text = "\
source https://api.nuget.org/v3/index.json
storage: none
// comment
/* nuget Not.This
nuget Nor.This */
framework: net8.0, net48
frameworks netstandard2.0
nuget a.core ~> 1.0 content: none # why
github o/r src/x.fs

group Build
  source \"https://user:word@feed.example/v3\"
  nuget A.Core
  clitool Fake
";
        let paket = read(text, LOCK_TEXT).unwrap();
        let packages: Vec<String> = paket
            .project
            .packages
            .iter()
            .map(|package| {
                format!(
                    "{:?} {} {}",
                    package.line, package.name, package.requirement
                )
            })
            .collect();
        assert_eq!(
            packages,
            [
                "Some(8) a.core 1.2",
                "Some(13) A.Core 1.3",
                "Some(14) Fake 6.0"
            ]
        );
        let left: Vec<&str> = paket
            .project
            .unmoved
            .iter()
            .map(|left| left.what.as_str())
            .collect();
        assert_eq!(left, ["github o/r"]);
        assert_eq!(paket.sources.len(), 2);
    }

    #[test]
    fn what_paket_would_refuse_is_an_error() {
        for (text, lock, want) in [
            (
                "nuget B",
                LOCK_TEXT,
                "line 1: paket.lock has no version of B; run `paket install` first",
            ),
            (
                "group Build\nnuget Deep",
                LOCK_TEXT,
                "line 2: paket.lock has no version of Deep",
            ),
            ("nuget", LOCK_TEXT, "line 1: nuget without a name"),
            (
                "nugget A.Core",
                LOCK_TEXT,
                "line 1: cannot read \"nugget A.Core\"",
            ),
            (
                "",
                "NUGET\n  remote: x\n    A.Core\n",
                "paket.lock: line 3: cannot read \"A.Core\"",
            ),
        ] {
            let error = read(text, lock).err().unwrap().to_string();
            assert!(error.starts_with(want), "{error}");
        }
    }
}
