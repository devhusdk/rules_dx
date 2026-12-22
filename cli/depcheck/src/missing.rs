use crate::DepcheckError;
use crate::consistency;
use crate::dep_key;
use crate::ecosystem::beam;
use crate::ecosystem::swift;
use crate::toml_util::parse_toml_lock;
use crate::usage;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_ecosystems::{Ecosystem, Language};
use dx_path::posix;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingDep {
    pub file: String,
    pub line: usize,
    pub name: String,
}

fn covers(module: &str, import: &str) -> bool {
    import == module
        || import
            .strip_prefix(module)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[inline]
pub fn find_missing(
    eco: Language,
    manifest: &Path,
    lock: &Path,
    sources: &Path,
    excepted: &[String],
) -> Result<Vec<MissingDep>, DepcheckError> {
    let declared = consistency::load_manifest(eco, manifest)?;
    let key = |name: &str| dep_key::normalize_dep_key(eco, name);
    let excepted_keys: BTreeSet<String> = excepted.iter().map(|name| key(name)).collect();
    let mut pinned = lock_packages(eco, lock)?;
    if eco == Language::Swift {
        let taken: BTreeSet<&str> = declared.values().map(|dep| dep.package.as_str()).collect();
        pinned
            .retain(|package| !taken.contains(package.as_str()) && !declared.contains_key(package));
        pinned = pinned
            .iter()
            .flat_map(|package| swift::module_candidates(lock, package))
            .collect();
    }
    let mut candidates: Vec<String> = pinned
        .into_iter()
        .filter(|name| {
            let normal = key(name);
            !declared.contains_key(&normal) && !excepted_keys.contains(&normal)
        })
        .collect();
    candidates.sort();
    candidates.dedup();
    let nested = match eco {
        Language::Rust => Ecosystem::Cargo.manifest_name(),
        Language::Python => Ecosystem::Uv.manifest_name(),
        Language::Ruby => Ecosystem::Ruby.manifest_name(),
        Language::Perl => Ecosystem::Cpan.manifest_name(),
        Language::Zig => Ecosystem::Zig.manifest_name(),
        Language::Julia => Ecosystem::Julia.manifest_name(),
        Language::Dart => Ecosystem::Pub.manifest_name(),
        Language::Php => Ecosystem::Composer.manifest_name(),
        Language::Elixir => Ecosystem::Hex.manifest_name(),
        Language::Erlang => "rebar.config",
        Language::Fortran => Ecosystem::Fpm.manifest_name(),
        Language::Dlang => Ecosystem::Dub.manifest_name(),
        Language::Haskell => "package.cabal",
        Language::Swift => Ecosystem::SwiftPm.manifest_name(),
        Language::Lua => Ecosystem::LuaRocks
            .lockfiles()
            .first()
            .map_or("", String::as_str),
        Language::Ocaml => dx_families::hub("opam").map_or("", |hub| hub.manifest.as_str()),
        Language::Ansible => Ecosystem::Ansible.manifest_name(),
        Language::Js
        | Language::Ts
        | Language::Go
        | Language::Java
        | Language::Kotlin
        | Language::Scala
        | Language::Csharp
        | Language::Fsharp
        | Language::Cc
        | Language::Powershell => Ecosystem::Npm.manifest_name(),
    };
    let found = usage::find_first_imports(eco, sources, nested, &candidates)?;
    Ok(found
        .into_iter()
        .map(|(name, (file, line))| MissingDep { file, line, name })
        .collect())
}

#[inline]
pub fn find_missing_go(
    manifest: &Path,
    sources: &Path,
    excepted: &[String],
) -> Result<Vec<MissingDep>, DepcheckError> {
    let text = dx_conflict::read_to_string(manifest).map_err(DepcheckError::ManifestIo)?;
    let file = dx_gomod::parse_mod(&text).map_err(DepcheckError::ManifestParse)?;
    let mut found: BTreeMap<String, MissingDep> = BTreeMap::new();
    for path in go_files(sources)? {
        let Some(bytes) = usage::read_source(&path)? else {
            continue;
        };
        let rel = posix(path.strip_prefix(sources).unwrap_or(&path));
        let source = String::from_utf8_lossy(&bytes);
        for (line, import) in go_imports(&source)? {
            let first = import.split('/').next().unwrap_or("");
            let declared = !first.contains('.')
                || covers(&file.module, &import)
                || file
                    .require
                    .iter()
                    .any(|item| covers(&item.module, &import))
                || excepted.iter().any(|name| covers(name, &import));
            if !declared {
                let _unused = found.entry(import.clone()).or_insert_with(|| MissingDep {
                    name: import,
                    file: rel.clone(),
                    line,
                });
            }
        }
    }
    Ok(found.into_values().collect())
}

pub(crate) fn go_files(root: &Path) -> Result<Vec<PathBuf>, DepcheckError> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in usage::list_dir(&dir)? {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            match usage::entry_kind(&entry) {
                usage::EntryKind::Dir => {
                    let skipped = matches!(
                        name.as_str(),
                        ".git" | "node_modules" | "vendor" | "testdata"
                    ) || name.starts_with("bazel-")
                        || name.starts_with('.')
                        || path.join(Ecosystem::Go.manifest_name()).is_file();
                    if !skipped {
                        stack.push(path);
                    }
                }
                usage::EntryKind::LinkedDir => {}
                usage::EntryKind::File | usage::EntryKind::Other => {
                    if Path::new(&name)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("go"))
                    {
                        out.push(path);
                    }
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

fn go_imports(text: &str) -> Result<Vec<(usize, String)>, DepcheckError> {
    let quoted =
        regex::Regex::new(r#"^\s*(?:[\w.]+\s+)?"([^"]+)""#).map_err(DepcheckError::SourcesRegex)?;
    let single = regex::Regex::new(r#"^import\s+(?:[\w.]+\s+)?"([^"]+)""#)
        .map_err(DepcheckError::SourcesRegex)?;
    let mut out = Vec::new();
    let mut in_block = false;
    for (at, line) in text.lines().enumerate() {
        if in_block {
            if line.trim_start().starts_with(')') {
                in_block = false;
            } else if let Some(found) = quoted.captures(line) {
                out.push((at + 1, found[1].to_owned()));
            }
        } else if line.starts_with("import") {
            if line.trim_end().ends_with('(') {
                in_block = true;
            } else if let Some(found) = single.captures(line) {
                out.push((at + 1, found[1].to_owned()));
            }
        }
    }
    Ok(out)
}

fn lock_packages(eco: Language, lock: &Path) -> Result<Vec<String>, DepcheckError> {
    match eco {
        Language::Rust => registry_packages(lock, eco),
        Language::Python => Ok(registry_packages(lock, eco)?
            .iter()
            .map(|name| crate::normalize_py(name))
            .collect()),
        Language::Js | Language::Ts => Ok(crate::parse_pnpm_lock(lock)?
            .package_names()
            .into_iter()
            .collect()),
        Language::Ruby => Ok(crate::parse_paren_lock(lock)?.into_keys().collect()),
        Language::Perl => Ok(crate::parse_perl_lock(lock)?.into_keys().collect()),
        Language::Julia => Ok(crate::parse_julia_lock(lock)?.into_keys().collect()),
        Language::Zig => Ok(crate::parse_zig_lock(lock)?.into_keys().collect()),
        Language::Dart => crate::dart_lock_candidates(lock),
        Language::Php => Ok(crate::parse_php_lock(lock)?.into_keys().collect()),
        Language::Elixir | Language::Erlang => {
            Ok(beam::parse_hex_lock(lock)?.into_keys().collect())
        }
        Language::Fortran => Ok(crate::parse_fortran_lock(lock)?.into_keys().collect()),
        Language::Dlang => Ok(crate::parse_d_lock(lock)?.into_keys().collect()),
        Language::Haskell => Ok(crate::parse_haskell_lock(lock)?
            .into_keys()
            .filter(|name| name != "base")
            .collect()),
        Language::Swift => Ok(crate::parse_swift_lock(lock)?.into_keys().collect()),
        Language::Powershell => Ok(crate::parse_powershell_lock(lock)?.into_keys().collect()),
        Language::Lua => Ok(crate::parse_lua_lock(lock)?.into_keys().collect()),
        Language::Ocaml => Ok(crate::parse_ocaml_lock(lock)?.into_keys().collect()),
        Language::Ansible => Ok(crate::parse_ansible_lock(lock)?.into_keys().collect()),
        Language::Go
        | Language::Java
        | Language::Kotlin
        | Language::Scala
        | Language::Csharp
        | Language::Fsharp
        | Language::Cc => Ok(Vec::new()),
    }
}

fn registry_packages(lock: &Path, eco: Language) -> Result<Vec<String>, DepcheckError> {
    let data = parse_toml_lock(lock)?;
    let mut out = Vec::new();
    for item in data
        .get("package")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
    {
        let Some(name) = item.get("name").and_then(|value| value.as_str()) else {
            continue;
        };
        let external = match (eco, item.get("source")) {
            (Language::Python, Some(source)) => {
                source.get("registry").is_some()
                    || source.get("git").is_some()
                    || source.get("url").is_some()
            }
            (_, source) => source.is_some(),
        };
        if external {
            out.push(name.to_owned());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::write_file;

    fn eco_case(eco: Language, files: &[(&str, &str)], manifest: &str, lock: &str) -> Vec<String> {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        for entry in files {
            let (rel, text) = (&entry.0, &entry.1);
            write_file(dir.path(), rel, text);
        }
        find_missing(
            eco,
            &dir.path().join(manifest),
            &dir.path().join(lock),
            dir.path(),
            &[],
        )
        .expect("find missing")
        .iter()
        .map(|item| format!("{}@{}:{}", item.name, item.file, item.line))
        .collect()
    }

    #[test]
    fn go_import_without_a_require_is_missing() {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        write_file(
            dir.path(),
            manifest(Ecosystem::Go),
            "module example.com/app\n\ngo 1.22\n\nrequire github.com/a/b v1.0.0\n",
        );
        write_file(
            dir.path(),
            "main.go",
            "package main\n\nimport (\n\t\"fmt\"\n\t\"example.com/app/util\"\n\tx \"github.com/a/b/sub\"\n\t\"github.com/c/d\"\n)\n\nimport \"github.com/e/f\"\n",
        );
        write_file(
            dir.path(),
            &format!("nested/{}", manifest(Ecosystem::Go)),
            "module example.com/nested\n",
        );
        write_file(
            dir.path(),
            "nested/n.go",
            "package n\nimport \"github.com/g/h\"\n",
        );
        for dir_name in ["vendor", "testdata", "node_modules", ".cache", "bazel-out"] {
            write_file(
                dir.path(),
                &format!("{dir_name}/skipped.go"),
                "package s\nimport \"github.com/i/j\"\n",
            );
        }
        write_file(
            dir.path(),
            "util/util.go",
            "package util\n\nimport (\n\t\"github.com/a/bc\"\n)\n\nvar table = []string{\n\t\"github.com/k/l\",\n}\n",
        );
        let manifest = dir.path().join(manifest(Ecosystem::Go));
        let found = find_missing_go(&manifest, dir.path(), &[]).expect("find missing");
        let got: Vec<(&str, &str, usize)> = found
            .iter()
            .map(|item| (item.name.as_str(), item.file.as_str(), item.line))
            .collect();
        assert_eq!(
            got,
            [
                ("github.com/a/bc", "util/util.go", 4),
                ("github.com/c/d", "main.go", 7),
                ("github.com/e/f", "main.go", 10),
            ]
        );
        let with_exception = find_missing_go(&manifest, dir.path(), &["github.com/e/f".into()])
            .expect("find missing");
        assert!(
            with_exception
                .iter()
                .all(|item| item.name != "github.com/e/f")
        );
        assert_eq!(with_exception.len(), found.len() - 1);
    }

    fn manifest(eco: Ecosystem) -> &'static str {
        eco.manifest_name()
    }

    #[test]
    fn npm_transitive_package_is_missing() {
        let text = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      react:\n        specifier: ^18\n        version: 18.0.0\npackages:\n  react@18.0.0:\n    resolution: {integrity: x}\n  lodash@4.0.0:\n    resolution: {integrity: x}\nsnapshots:\n  react@18.0.0: {}\n  lodash@4.0.0: {}\n";
        let got = eco_case(
            Language::Js,
            &[
                (
                    manifest(Ecosystem::Npm),
                    "{\"dependencies\": {\"react\": \"^18\"}}",
                ),
                (Ecosystem::Npm.lockfile(), text),
                (
                    "src/a.js",
                    "import React from 'react';\nconst l = require('lodash/fp');\n",
                ),
            ],
            manifest(Ecosystem::Npm),
            Ecosystem::Npm.lockfile(),
        );
        assert_eq!(got, vec!["lodash@src/a.js:2"]);
    }

    #[test]
    fn ruby_transitive_gem_is_missing() {
        let text = "GEM\n  remote: https://rubygems.org/\n  specs:\n    rack (3.0.0)\n    sinatra (3.0.0)\n      rack (~> 3)\n";
        let got = eco_case(
            Language::Ruby,
            &[
                (
                    manifest(Ecosystem::Ruby),
                    "source 'https://rubygems.org'\ngem 'sinatra'\n",
                ),
                (Ecosystem::Ruby.lockfile(), text),
                ("app.rb", "require 'sinatra'\nrequire 'rack/utils'\n"),
            ],
            manifest(Ecosystem::Ruby),
            Ecosystem::Ruby.lockfile(),
        );
        assert_eq!(got, vec!["rack@app.rb:2"]);
    }

    #[test]
    fn rust_transitive_crate_is_missing_but_local_mod_is_not() {
        let text = "version = 3\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\nsource = \"registry+https://x\"\n\n[[package]]\nname = \"itoa\"\nversion = \"1.0.0\"\nsource = \"registry+https://x\"\n\n[[package]]\nname = \"time\"\nversion = \"0.3.0\"\nsource = \"registry+https://x\"\n";
        let got = eco_case(
            Language::Rust,
            &[
                (
                    manifest(Ecosystem::Cargo),
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1\"\n",
                ),
                (Ecosystem::Cargo.lockfile(), text),
                (
                    "src/lib.rs",
                    "mod time;\nuse serde::Serialize;\n\nfn f() {\n    itoa::Buffer::new();\n    time::now();\n}\n",
                ),
                (
                    &format!("member/{}", manifest(Ecosystem::Cargo)),
                    "[package]\nname = \"m\"\n",
                ),
                ("member/src/lib.rs", "use time::Duration;\n"),
            ],
            manifest(Ecosystem::Cargo),
            Ecosystem::Cargo.lockfile(),
        );
        assert_eq!(got, vec!["itoa@src/lib.rs:5"]);
    }

    #[test]
    fn an_excepted_package_is_not_missing() {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        write_file(
            dir.path(),
            manifest(Ecosystem::Cargo),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
        );
        write_file(
            dir.path(),
            Ecosystem::Cargo.lockfile(),
            "version = 3\n\n[[package]]\nname = \"itoa\"\nversion = \"1.0.0\"\nsource = \"registry+https://x\"\n\n[[package]]\nname = \"proc-macro2\"\nversion = \"1.0.0\"\nsource = \"registry+https://x\"\n",
        );
        write_file(
            dir.path(),
            "src/lib.rs",
            "use itoa::Buffer;\nuse proc_macro2::Span;\n",
        );
        for (excepted, want) in [
            (vec![], vec!["itoa", "proc-macro2"]),
            (vec!["proc-macro2".to_owned()], vec!["itoa"]),
        ] {
            let found = find_missing(
                Language::Rust,
                &dir.path().join(manifest(Ecosystem::Cargo)),
                &dir.path().join(Ecosystem::Cargo.lockfile()),
                dir.path(),
                &excepted,
            )
            .expect("find missing");
            let names: Vec<&str> = found.iter().map(|item| item.name.as_str()).collect();
            assert_eq!(names, want, "{excepted:?}");
        }
    }

    #[test]
    fn uv_transitive_package_is_missing() {
        let text = "version = 1\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = { editable = \".\" }\n\n[[package]]\nname = \"requests\"\nversion = \"2.0.0\"\nsource = { registry = \"https://pypi.org/simple\" }\n\n[[package]]\nname = \"urllib3\"\nversion = \"2.0.0\"\nsource = { registry = \"https://pypi.org/simple\" }\n";
        let got = eco_case(
            Language::Python,
            &[
                (
                    manifest(Ecosystem::Uv),
                    "[project]\nname = \"app\"\nversion = \"0.1.0\"\ndependencies = [\"requests>=2\"]\n",
                ),
                (Ecosystem::Uv.lockfile(), text),
                (
                    "app/main.py",
                    "import requests\nimport app\n\nfrom urllib3 import PoolManager\n",
                ),
            ],
            manifest(Ecosystem::Uv),
            Ecosystem::Uv.lockfile(),
        );
        assert_eq!(got, vec!["urllib3@app/main.py:4"]);
    }
}
