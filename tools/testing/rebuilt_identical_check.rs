use dx_path_resolve::Resolver;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const FILES_ENV: &str = "DX_REBUILT_IDENTICAL_FILES";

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

fn compare(first: &Outputs, second: &Outputs) -> Result<Vec<String>, String> {
    if first.is_empty() && second.is_empty() {
        return Err("the target has no output files".to_owned());
    }
    let mut differences = Vec::new();
    for (name, path) in first {
        let Some(other) = second.get(name) else {
            differences.push(format!("only in the first build: {name}"));
            continue;
        };
        let read = |file: &Path| fs::read(file).map_err(|err| format!("{}: {err}", file.display()));
        let (left, right) = (read(path)?, read(other)?);
        if left != right {
            let offset = left.iter().zip(&right).take_while(|(a, b)| a == b).count();
            differences.push(format!(
                "differs from byte {offset}: {name} ({} and {} bytes)",
                left.len(),
                right.len()
            ));
        }
    }
    differences.extend(
        second
            .keys()
            .filter(|name| !first.contains_key(*name))
            .map(|name| format!("only in the second build: {name}")),
    );
    Ok(differences)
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
    let [first, second] = variants;
    compare(&first, &second)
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
    use super::{Outputs, add, compare, parse};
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
