use dx_path_resolve::Resolver;
use std::collections::BTreeMap;
use std::env;
use std::fmt;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const FILES_ENV: &str = "DX_REBUILT_IDENTICAL_FILES";

const OUTPUTS_ENV: &str = "TEST_UNDECLARED_OUTPUTS_DIR";

type Outputs = BTreeMap<String, PathBuf>;

fn add(outputs: &mut Outputs, name: &str, path: &Path) -> Result<(), String> {
    let failed = |err: io::Error| format!("{}: {err}", path.display());
    if !fs::metadata(path).map_err(failed)?.is_dir() {
        drop(outputs.insert(name.to_owned(), path.to_path_buf()));
        return Ok(());
    }
    for entry in fs::read_dir(path).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let child = format!("{name}/{}", entry.file_name().to_string_lossy());
        add(outputs, &child, &entry.path())?;
    }
    Ok(())
}

type Entries<'list> = Vec<(&'list str, &'list str)>;

fn parse(list: &str) -> Result<[Entries<'_>; 2], String> {
    let mut variants = [Vec::new(), Vec::new()];
    for line in list.lines() {
        let mut fields = line.split('\t');
        let (Some(variant), Some(key), Some(name), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(format!("bad line: {line}"));
        };
        let [first, second] = &mut variants;
        match variant {
            "first" => first.push((key, name)),
            "second" => second.push((key, name)),
            _ => return Err(format!("bad variant: {line}")),
        }
    }
    Ok(variants)
}

enum Difference {
    OnlyFirst(String),
    OnlySecond(String),
    Bytes {
        name: String,
        offset: usize,
        sizes: (usize, usize),
    },
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OnlyFirst(name) => write!(f, "only in the first build: {name}"),
            Self::OnlySecond(name) => write!(f, "only in the second build: {name}"),
            Self::Bytes {
                name,
                offset,
                sizes: (left, right),
            } => write!(
                f,
                "differs from byte {offset}: {name} ({left} and {right} bytes)"
            ),
        }
    }
}

fn compare(first: &Outputs, second: &Outputs) -> Result<Vec<Difference>, String> {
    if first.is_empty() && second.is_empty() {
        return Err("the target has no output files".to_owned());
    }
    let mut differences = Vec::new();
    for (name, path) in first {
        let Some(other) = second.get(name) else {
            differences.push(Difference::OnlyFirst(name.clone()));
            continue;
        };
        let (left, right) = (read(path)?, read(other)?);
        if left != right {
            let offset = left.iter().zip(&right).take_while(|(a, b)| a == b).count();
            differences.push(Difference::Bytes {
                name: name.clone(),
                offset,
                sizes: (left.len(), right.len()),
            });
        }
    }
    differences.extend(
        second
            .keys()
            .filter(|name| !first.contains_key(*name))
            .map(|name| Difference::OnlySecond(name.clone())),
    );
    Ok(differences)
}

fn read(file: &Path) -> Result<Vec<u8>, String> {
    fs::read(file).map_err(|err| format!("{}: {err}", file.display()))
}

/// Copies both builds of each file whose bytes differ to `<dir>/first/<name>` and `<dir>/second/<name>`, so the test's
/// undeclared outputs hold what a byte offset alone cannot explain.
fn keep(dir: &Path, variants: &[Outputs; 2], differences: &[Difference]) -> Result<(), String> {
    for difference in differences {
        let Difference::Bytes { name, .. } = difference else {
            continue;
        };
        for (variant, outputs) in ["first", "second"].into_iter().zip(variants) {
            let to = dir.join(variant).join(name);
            let failed = |err: io::Error| format!("{}: {err}", to.display());
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(failed)?;
            }
            let _bytes = fs::copy(&outputs[name], &to).map_err(failed)?;
        }
    }
    Ok(())
}

fn run() -> Result<Vec<String>, String> {
    let list_key = env::var(FILES_ENV).map_err(|err| format!("{FILES_ENV}: {err}"))?;
    let resolver = Resolver::for_process().map_err(|err| err.to_string())?;
    let find = |key: &str| resolver.lookup(key).map_err(|err| err.to_string());
    let list_path = find(&list_key)?;
    let list =
        fs::read_to_string(&list_path).map_err(|err| format!("{}: {err}", list_path.display()))?;
    let mut variants = [Outputs::new(), Outputs::new()];
    for (outputs, entries) in variants.iter_mut().zip(parse(&list)?) {
        for (entry, name) in entries {
            add(outputs, name, &find(entry)?)?;
        }
    }
    let [first, second] = &variants;
    let differences = compare(first, second)?;
    if let Some(dir) = env::var_os(OUTPUTS_ENV) {
        keep(Path::new(&dir), &variants, &differences)?;
    }
    Ok(differences.iter().map(ToString::to_string).collect())
}

fn main() -> ExitCode {
    let lines = match run() {
        Ok(differences) if differences.is_empty() => return ExitCode::SUCCESS,
        Ok(differences) => differences,
        Err(error) => vec![error],
    };
    for line in lines {
        drop(writeln!(io::stderr(), "rebuilt_identical_check: {line}"));
    }
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::{Outputs, add, compare, keep, parse};
    use dx_test_scratch::{tempdir, write_file};
    use std::path::Path;

    fn outputs(root: &Path, files: &[(&str, &str)]) -> Outputs {
        for (name, text) in files {
            write_file(root, name, text);
        }
        let mut found = Outputs::new();
        add(&mut found, "out", root).expect("walk");
        found
    }

    fn differences(first: &[(&str, &str)], second: &[(&str, &str)]) -> Result<Vec<String>, String> {
        let roots = [tempdir("rebuilt-first"), tempdir("rebuilt-second")];
        compare(
            &outputs(roots[0].path(), first),
            &outputs(roots[1].path(), second),
        )
        .map(|found| found.iter().map(ToString::to_string).collect())
    }

    #[test]
    fn equal_trees_have_no_differences() {
        let files = [("a.txt", "a"), ("sub/b.txt", "b")];
        assert_eq!(differences(&files, &files), Ok(Vec::new()));
    }

    #[test]
    fn every_difference_names_its_file() {
        assert_eq!(
            differences(
                &[("a.txt", "same"), ("sub/b.txt", "one 1"), ("old", "")],
                &[("a.txt", "same"), ("sub/b.txt", "one 2"), ("new", "")],
            ),
            Ok(vec![
                "only in the first build: out/old".to_owned(),
                "differs from byte 4: out/sub/b.txt (5 and 5 bytes)".to_owned(),
                "only in the second build: out/new".to_owned(),
            ])
        );
    }

    #[test]
    fn both_builds_of_each_differing_file_are_kept() {
        let roots = [tempdir("rebuilt-first"), tempdir("rebuilt-second")];
        let variants = [
            outputs(
                roots[0].path(),
                &[("same", "x"), ("sub/b", "one 1"), ("old", "")],
            ),
            outputs(
                roots[1].path(),
                &[("same", "x"), ("sub/b", "one 2"), ("new", "")],
            ),
        ];
        let kept = tempdir("rebuilt-kept");
        let found = compare(&variants[0], &variants[1]).expect("compare");
        keep(kept.path(), &variants, &found).expect("keep");
        let read = |path: &str| std::fs::read_to_string(kept.path().join(path)).expect(path);
        assert_eq!(
            (read("first/out/sub/b"), read("second/out/sub/b")),
            ("one 1".to_owned(), "one 2".to_owned())
        );
        for absent in ["first/out/same", "first/out/old", "second/out/new"] {
            assert!(!kept.path().join(absent).exists(), "{absent}");
        }
    }

    #[test]
    fn a_target_without_files_is_an_error() {
        assert_eq!(
            differences(&[], &[]),
            Err("the target has no output files".to_owned())
        );
    }

    #[test]
    fn a_missing_output_is_an_error() {
        let mut found = Outputs::new();
        assert!(add(&mut found, "out", Path::new("no/such/file")).is_err());
    }

    #[test]
    fn the_list_names_a_variant_a_key_and_a_name_per_line() {
        assert_eq!(
            parse("first\tm/a\ta\nsecond\tm/b\ta\n"),
            Ok([vec![("m/a", "a")], vec![("m/b", "a")]])
        );
        for bad in ["first\tm/a", "third\tm/a\ta", "first\tm/a\ta\tb"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
