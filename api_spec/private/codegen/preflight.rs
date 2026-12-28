use std::collections::BTreeMap;
use std::fs;

use quality_preflight::api_spec_preflight::{check_root, openapi_root_problem};

struct Args {
    docs: Vec<(String, String)>,
    root: String,
    stamp: String,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut root = None;
    let mut docs = Vec::new();
    let mut stamp = None;
    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        let value = iter.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--root" => root = Some(value.clone()),
            "--stamp" => stamp = Some(value.clone()),
            "--doc" => {
                let (short, path) = value
                    .split_once('=')
                    .ok_or_else(|| format!("--doc {value} is not WORKSPACE_PATH=FILE"))?;
                docs.push((short.to_owned(), path.to_owned()));
            }
            other => return Err(format!("unknown flag {other}")),
        }
    }
    Ok(Args {
        docs,
        root: root.ok_or("--root is required")?,
        stamp: stamp.ok_or("--stamp is required")?,
    })
}

fn problems(root: &str, docs: &BTreeMap<String, String>) -> Vec<String> {
    let Some(text) = docs.get(root) else {
        return vec![format!(
            "{root} dx/api-spec-unresolved-ref the root is not among the staged documents"
        )];
    };
    let mut found = Vec::new();
    if let Some(problem) = openapi_root_problem(text) {
        found.push(problem);
    }
    found.extend(check_root(root, docs));
    let mut lines: Vec<String> = found
        .into_iter()
        .map(|problem| {
            format!(
                "{} {} {}",
                problem.shown_in(root),
                problem.rule,
                problem.message
            )
        })
        .collect();
    lines.dedup();
    lines
}

fn run(args: &[String]) -> Result<Vec<String>, String> {
    let parsed = parse(args)?;
    let mut docs = BTreeMap::new();
    for (short, path) in &parsed.docs {
        let bytes = fs::read(path).map_err(|err| format!("read {path}: {err}"))?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let _unused1 = docs.insert(short.clone(), text);
    }
    let lines = problems(&parsed.root, &docs);
    if lines.is_empty() {
        fs::write(&parsed.stamp, "ok\n").map_err(|err| format!("write {}: {err}", parsed.stamp))?;
    }
    Ok(lines)
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    match run(args) {
        Ok(lines) if lines.is_empty() => 0,
        Ok(lines) => {
            for line in lines {
                eprintln!("{line}");
            }
            1
        }
        Err(err) => {
            eprintln!("openapi codegen preflight: {err}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn docs(files: &[(&str, &str)]) -> BTreeMap<String, String> {
        files
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn rules(lines: &[String]) -> Vec<&str> {
        lines
            .iter()
            .filter_map(|line| line.split(' ').nth(1))
            .collect()
    }

    #[test]
    fn clean_root_with_fragment_passes() {
        let documents = docs(&[
            (
                "a/root.yaml",
                "openapi: 3.1.0\ncomponents:\n  schemas:\n    P:\n      $ref: refs/p.yaml\n",
            ),
            ("a/refs/p.yaml", "type: object\n"),
        ]);
        assert_eq!(problems("a/root.yaml", &documents), Vec::<String>::new());
    }

    #[test]
    fn asyncapi_and_swagger_roots_fail() {
        for text in ["asyncapi: 3.0.0\n", "swagger: '2.0'\n"] {
            let documents = docs(&[("r.yaml", text)]);
            assert_eq!(rules(&problems("r.yaml", &documents)), ["dx/api-spec-root"]);
        }
    }

    #[test]
    fn remote_and_unresolved_refs_fail() {
        let remote = docs(&[(
            "r.yaml",
            "openapi: 3.1.0\nx:\n  $ref: https://e.com/a.yaml\n",
        )]);
        assert_eq!(
            rules(&problems("r.yaml", &remote)),
            ["dx/api-spec-remote-ref"]
        );
        let missing = docs(&[("r.yaml", "openapi: 3.1.0\nx:\n  $ref: gone.yaml\n")]);
        assert_eq!(
            rules(&problems("r.yaml", &missing)),
            ["dx/api-spec-unresolved-ref"]
        );
    }

    #[test]
    fn syntax_error_fails_once() {
        let documents = docs(&[("r.yaml", "openapi: [\n")]);
        assert_eq!(
            rules(&problems("r.yaml", &documents)),
            ["dx/api-spec-syntax"]
        );
    }

    #[test]
    fn parse_rejects_bad_flags() {
        let bad = |args: &[&str]| {
            parse(
                &args
                    .iter()
                    .map(|item| (*item).to_owned())
                    .collect::<Vec<_>>(),
            )
            .is_err()
        };
        assert!(bad(&["--root", "r"]));
        assert!(bad(&["--bogus", "x"]));
        assert!(bad(&["--root", "r", "--stamp", "s", "--doc", "nope"]));
    }
}
