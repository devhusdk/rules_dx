use alloc::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use toml::{Spanned, Table, Value};

use crate::{Error, checked, read_toml, spanned_error};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    pub name: String,
    pub path: Option<String>,
    pub registries: Vec<Option<String>>,
    pub release: Release,
    pub repository: Option<String>,
    pub revision: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Release {
    Git,
    Path,
    Stdlib,
    Version(String),
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub struct Project {
    pub deps: BTreeMap<String, String>,
    pub extras: BTreeMap<String, String>,
    pub weakdeps: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Lock {
    deps: Option<BTreeMap<String, Spanned<Vec<Spanned<Table>>>>>,
    manifest_format: Option<Spanned<String>>,
    #[serde(default)]
    registries: Registries,
}

type Registries = BTreeMap<String, RegistryEntry>;

#[derive(Deserialize)]
struct RegistryEntry {
    url: Option<String>,
}

#[inline]
pub fn project(input: &str) -> Result<Project, Error> {
    read_toml(checked(input)?)
}

#[inline]
pub fn packages(input: &str) -> Result<Vec<Package>, Error> {
    let text = checked(input)?;
    let manifest: Lock = read_toml(text)?;
    let unsupported = |format: &str| {
        format!(
            "unsupported lock format {format} (regenerate it with Julia 1.7 or newer for format 2.0 or 2.1)"
        )
    };
    let format = manifest
        .manifest_format
        .ok_or_else(|| Error::at(1, &unsupported("1.0")))?;
    if !matches!(format.get_ref().as_str(), "2.0" | "2.1") {
        return Err(spanned_error(text, &format, &unsupported(format.get_ref())));
    }
    let deps = manifest
        .deps
        .ok_or_else(|| Error::at(1, "no deps table in the lock"))?;
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for (name, entries) in deps {
        if entries.get_ref().is_empty() {
            return Err(spanned_error(
                text,
                &entries,
                &format!("no entry for {name}"),
            ));
        }
        for entry in entries.into_inner() {
            let package = package(&name, entry.get_ref(), &manifest.registries, &mut seen)
                .map_err(|problem| spanned_error(text, &entry, &format!("{name} has {problem}")))?;
            found.push(package);
        }
    }
    Ok(found)
}

fn registry_names(entry: &Table) -> Result<Vec<&str>, String> {
    let unreadable = || "no text as its registries".to_owned();
    match entry.get("registries") {
        None => Ok(Vec::new()),
        Some(Value::Array(names)) => names
            .iter()
            .map(|name| name.as_str().ok_or_else(unreadable))
            .collect(),
        Some(name) => Ok(vec![name.as_str().ok_or_else(unreadable)?]),
    }
}

fn package(
    name: &str,
    entry: &Table,
    known: &Registries,
    seen: &mut BTreeSet<String>,
) -> Result<Package, String> {
    let string = |key: &str| match entry.get(key) {
        None => Ok(None),
        Some(Value::String(value)) if !value.trim().is_empty() => Ok(Some(value.clone())),
        Some(_) => Err(format!("no text as its {key}")),
    };
    let mut is_stdlib = true;
    for key in entry.keys() {
        match key.as_str() {
            "deps" | "extensions" | "julia" | "syntax" | "uuid" | "weakdeps" => {}
            "apps" | "entryfile" | "git-tree-sha1" | "path" | "pinned" | "registries"
            | "registry" | "repo-rev" | "repo-subdir" | "repo-url" | "version" => {
                is_stdlib = false;
            }
            _ => return Err(format!("the unknown key {key}")),
        }
    }
    let uuid = string("uuid")?.ok_or("no uuid")?;
    if !seen.insert(uuid.to_lowercase()) {
        return Err(format!("the uuid {uuid} of an earlier entry"));
    }
    let path = string("path")?;
    let repository = string("repo-url")?;
    let tree = string("git-tree-sha1")?;
    let release = if let Some(version) = string("version")? {
        Release::Version(version)
    } else if path.is_some() {
        Release::Path
    } else if repository.is_some() || tree.is_some() {
        Release::Git
    } else if is_stdlib {
        Release::Stdlib
    } else {
        return Err("no version".to_owned());
    };
    Ok(Package {
        name: name.to_owned(),
        path,
        registries: registry_names(entry)?
            .into_iter()
            .map(|registry| known.get(registry)?.url.clone())
            .collect(),
        release,
        repository,
        revision: tree,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs};

    const MANIFEST: &str = r#"julia_version = "1.13.5"
manifest_format = "2.0"

[[deps.Dates]]
deps = ["Printf"]
uuid = "u1"

[[deps.Fork]]
git-tree-sha1 = "abc"
repo-url = "https://example.com/Fork.jl"
uuid = "u2"

[[deps.JSON]]
git-tree-sha1 = "def"
registries = "General"
uuid = "u3"
version = "0.21.4"

    [deps.JSON.extensions]
    JSONArrowExt = ["ArrowTypes"]

[[deps.JSON]]
uuid = "u4"
version = "1.0.0+1"

[[deps.Local]]
path = "dev/Local"
uuid = "u5"
"#;

    #[test]
    fn a_manifest_lists_every_entry() {
        let version = |text: &str| Release::Version(text.to_owned());
        let mut want: Vec<Package> = [
            ("Dates", Release::Stdlib, None, None, None),
            (
                "Fork",
                Release::Git,
                None,
                Some("https://example.com/Fork.jl"),
                Some("abc"),
            ),
            ("JSON", version("0.21.4"), None, None, Some("def")),
            ("JSON", version("1.0.0+1"), None, None, None),
            ("Local", Release::Path, Some("dev/Local"), None, None),
        ]
        .into_iter()
        .map(|(name, release, path, repository, revision)| Package {
            name: name.to_owned(),
            path: path.map(str::to_owned),
            registries: Vec::new(),
            release,
            repository: repository.map(str::to_owned),
            revision: revision.map(str::to_owned),
        })
        .collect();
        want[2].registries = vec![None];
        for text in [
            MANIFEST.to_owned(),
            MANIFEST.replace('\n', "\r\n"),
            format!("\u{feff}{MANIFEST}"),
            MANIFEST.replace("\"2.0\"", "\"2.1\""),
        ] {
            assert_eq!(packages(&text), Ok(want.clone()), "{text}");
        }
        assert_eq!(
            packages("manifest_format = \"2.0\"\n\n[deps]\n"),
            Ok(Vec::new())
        );
    }

    #[test]
    fn a_package_names_the_url_of_each_registry() {
        let general = Some("https://github.com/JuliaRegistries/General.git".to_owned());
        let own = Some("https://git.example.com/own.git".to_owned());
        for (listed, want) in [
            ("\"General\"", vec![general.clone()]),
            ("[\"General\", \"Own\"]", vec![general, own]),
            ("\"Unlisted\"", vec![None]),
            ("\"NoUrl\"", vec![None]),
            ("[]", Vec::new()),
        ] {
            let text = format!(
                "manifest_format = \"2.1\"\n[[deps.A]]\nregistries = {listed}\nuuid = \"u1\"\nversion = \"1.0.0\"\n[registries.General]\nurl = \"https://github.com/JuliaRegistries/General.git\"\nuuid = \"r1\"\n[registries.Own]\nurl = \"https://git.example.com/own.git\"\nuuid = \"r2\"\n[registries.NoUrl]\nuuid = \"r3\"\n"
            );
            let found = packages(&text).expect(&text);
            assert_eq!(found[0].registries, want, "{text}");
        }
    }

    #[test]
    fn a_manifest_that_cannot_be_read_exactly_is_refused_with_its_line() {
        for (from, to, message, line) in [
            ("[[deps.Fork]]", "[[deps.Fork]", "unclosed", 8),
            (
                "manifest_format = \"2.0\"\n",
                "",
                "unsupported lock format 1.0 (regenerate",
                1,
            ),
            ("\"2.0\"", "\"3.0\"", "unsupported lock format 3.0 (", 2),
            (
                "\"2.0\"",
                "2.0",
                "invalid type: floating point `2.0`, expected a string",
                2,
            ),
            (
                "\"2.0\"",
                "\"2.0\"\nmanifest_format = \"2.0\"",
                "duplicate key",
                3,
            ),
            (
                "\"2.0\"",
                "\"2.0\"\ndeps = 1",
                "cannot extend value of type integer",
                5,
            ),
            (
                "[[deps.Fork]]",
                "[deps.Fork]",
                "invalid type: map, expected a sequence",
                8,
            ),
            ("uuid = \"u1\"\n", "", "Dates has no uuid", 4),
            (
                "uuid = \"u1\"",
                "uuid = 1",
                "Dates has no text as its uuid",
                4,
            ),
            (
                "uuid = \"u1\"",
                "uuid = \"\"",
                "Dates has no text as its uuid",
                4,
            ),
            (
                "uuid = \"u4\"",
                "uuid = \"U3\"",
                "JSON has the uuid U3 of an earlier entry",
                22,
            ),
            (
                "uuid = \"u1\"",
                "uuid = \"u1\"\ntag = \"1.0.0\"",
                "Dates has the unknown key tag",
                4,
            ),
            (
                "version = \"0.21.4\"",
                "version = \"0.21.4\"\ntag = 1",
                "JSON has the unknown key tag",
                13,
            ),
            (
                "uuid = \"u1\"",
                "uuid = \"u1\"\nregistries = \"General\"",
                "Dates has no version",
                4,
            ),
            (
                "registries = \"General\"",
                "registries = [1]",
                "JSON has no text as its registries",
                13,
            ),
            (
                "version = \"1.0.0+1\"",
                "version = 1.0",
                "JSON has no text as its version",
                22,
            ),
            (
                "version = \"1.0.0+1\"",
                "version = \"\"",
                "JSON has no text as its version",
                22,
            ),
            (
                "version = \"1.0.0+1\"",
                "version = \"1\"\nversion = \"2\"",
                "duplicate key",
                25,
            ),
            (
                "path = \"dev/Local\"",
                "path = true",
                "Local has no text as its path",
                26,
            ),
            (
                "repo-url = \"https://example.com/Fork.jl\"",
                "repo-url = []",
                "Fork has no text as its repo-url",
                8,
            ),
            (
                "git-tree-sha1 = \"abc\"",
                "git-tree-sha1 = 1",
                "Fork has no text as its git-tree-sha1",
                8,
            ),
        ] {
            assert!(MANIFEST.contains(from), "{from}");
            let broken = MANIFEST.replacen(from, to, 1);
            for text in [broken.replace('\n', "\r\n"), broken] {
                let error = packages(&text).expect_err(&text);
                assert!(error.to_string().starts_with(message), "{text}{error}");
                assert_eq!(error.line(), Some(line), "{text}{error}");
            }
        }
        for (text, message, line) in [
            (
                "manifest_format = \"2.0\"\n",
                "no deps table in the lock",
                1,
            ),
            (
                "manifest_format = \"2.0\"\ndeps = []\n",
                "invalid type: sequence, expected a map",
                2,
            ),
            (
                "manifest_format = \"2.0\"\n[deps]\nA = []\n",
                "no entry for A",
                3,
            ),
            (
                "manifest_format = \"2.0\"\n[deps]\nA = [1]\n",
                "invalid type: integer `1`, expected a map",
                3,
            ),
        ] {
            let error = packages(text).expect_err(text);
            assert!(error.to_string().starts_with(message), "{text}{error}");
            assert_eq!(error.line(), Some(line), "{text}{error}");
        }
    }

    #[test]
    fn a_project_lists_its_three_dependency_tables() {
        let text = "name = \"P\"\n[deps]\nA = \"u1\"\n[weakdeps]\nW = \"u2\"\n[extras]\nTest = \"u3\"\n[compat]\nA = \"1\"\n";
        for form in [text.to_owned(), text.replace('\n', "\r\n")] {
            let found = project(&form).expect(&form);
            let names = [found.deps, found.weakdeps, found.extras]
                .map(|table| table.into_keys().collect::<Vec<_>>());
            assert_eq!(names, [["A"], ["W"], ["Test"]]);
        }
        assert_eq!(project("name = \"P\"\n"), Ok(Project::default()));
        for (broken, message, line) in [
            (
                "[deps]\nA = 1\n",
                "invalid type: integer `1`, expected a string",
                2,
            ),
            ("[deps]\nA = \"u1\"\nA = \"u1\"\n", "duplicate key", 3),
            (
                "name = \"P\"\nweakdeps = [\"W\"]\n",
                "invalid type: sequence, expected a map",
                2,
            ),
            (
                "\nextras = \"Test\"\n",
                "invalid type: string \"Test\", expected a map",
                2,
            ),
            (
                "[deps]\n<<<<<<< HEAD\nA = \"u1\"\n",
                "merge conflict marker",
                2,
            ),
        ] {
            let error = project(broken).expect_err(broken);
            assert!(error.to_string().starts_with(message), "{broken}{error}");
            assert!(error.line().is_none_or(|at| at == line), "{broken}{error}");
        }
    }

    #[test]
    fn the_locks_that_julia_wrote_are_read() {
        for key in ["JULIA_MANIFEST", "JULIA_TOOLS_MANIFEST"] {
            let path = env::var_os(key).expect(key);
            let found = packages(&fs::read_to_string(path).expect("lock")).expect("packages");
            assert!(
                found.iter().any(|package| package.name == "Preferences"),
                "{key}"
            );
        }
    }
}
