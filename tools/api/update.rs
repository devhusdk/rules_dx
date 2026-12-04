//! Regenerates or checks the public API snapshot under `api/`.

mod forwards;
mod page;
mod snapshot;

use core::error::Error;
use std::env;
use std::fs;
use std::path::PathBuf;

const FORWARDS: &str = "api/forwards.json";

const RERUN: &str = "run `bazel run //tools/api:update` and commit the result";

#[derive(Debug, PartialEq)]
struct Args {
    check: bool,
    page: Option<PathBuf>,
}

fn parse_args(mut argv: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut parsed = Args {
        check: false,
        page: None,
    };
    while let Some(arg) = argv.next() {
        match arg.as_str() {
            "--check" => parsed.check = true,
            "--page" => {
                parsed.page = Some(PathBuf::from(argv.next().ok_or("--page needs a path")?));
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(parsed)
}

fn sync(files: &[(PathBuf, String)], check: bool) -> Result<(), String> {
    if check {
        let stale: Vec<String> = files
            .iter()
            .filter(|entry| fs::read_to_string(&entry.0).ok().as_ref() != Some(&entry.1))
            .map(|entry| entry.0.display().to_string())
            .collect();
        return if stale.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "stale: {}. If the change is intended, {RERUN}",
                stale.join(", ")
            ))
        };
    }
    for entry in files {
        fs::write(&entry.0, &entry.1).map_err(|error| format!("{}: {error}", entry.0.display()))?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = parse_args(env::args().skip(1))?;
    let root = if args.page.is_some() {
        PathBuf::from(".")
    } else {
        let root = env::var("BUILD_WORKSPACE_DIRECTORY")
            .map_err(|error| format!("run with `bazel run //tools/api:update`: {error}"))?;
        PathBuf::from(root)
    };
    let dir = root.join("api");
    let read_builds = |paths: Vec<String>| -> Result<Vec<(String, String)>, String> {
        paths
            .into_iter()
            .map(|path| {
                let file = root.join(&path);
                let text = fs::read_to_string(&file)
                    .map_err(|error| format!("{}: {error}", file.display()))?;
                Ok((snapshot::package_of(&path)?, text))
            })
            .collect()
    };
    let builds = snapshot::Builds {
        commands: read_builds(snapshot::command_build_paths()?)?,
        langs: read_builds(snapshot::lang_build_paths()?)?,
        packages: read_builds(snapshot::package_build_paths()?)?,
    };
    let runfiles = runfiles::Runfiles::create()?;
    let mut starlark = Vec::new();
    for key in env::var("DX_API_STARLARK")?.split_whitespace() {
        let file = runfiles::rlocation!(runfiles, key)
            .ok_or_else(|| format!("{key} is not in the runfiles"))?;
        starlark.push(fs::read(&file).map_err(|error| format!("{}: {error}", file.display()))?);
    }
    let forwards_path = root.join(FORWARDS);
    let query_key = env::var("DX_API_FORWARDS_QUERY")?;
    let query_path = runfiles::rlocation!(runfiles, &query_key)
        .ok_or_else(|| format!("{query_key} is not in the runfiles"))?;
    let query = fs::read_to_string(&query_path)
        .map_err(|error| format!("{}: {error}", query_path.display()))?;
    let forwards = forwards::forwards_json(&query)?;
    let files = snapshot::render(&builds, &starlark, &forwards)?;
    let snapshot_file = |name: &str| {
        files
            .get(name)
            .ok_or_else(|| format!("the snapshot has no {name}"))
    };
    let surface = page::render(
        snapshot_file("cli.json")?,
        snapshot_file("starlark.json")?,
        snapshot_file("labels.txt")?,
        &snapshot::schemas_txt(),
    )?;
    if let Some(out) = args.page.as_ref() {
        fs::write(out, surface).map_err(|error| format!("{}: {error}", out.display()))?;
        return Ok(());
    }
    let mut outputs: Vec<(PathBuf, String)> = files
        .into_iter()
        .map(|(name, text)| (dir.join(name), text))
        .collect();
    outputs.push((forwards_path, forwards));
    sync(&outputs, args.check)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Result<Args, String> {
        parse_args(items.iter().map(|item| (*item).to_owned()))
    }

    #[test]
    fn args_take_check() {
        assert_eq!(
            args(&["--check"]),
            Ok(Args {
                check: true,
                page: None
            })
        );
        assert_eq!(
            args(&[]),
            Ok(Args {
                check: false,
                page: None
            })
        );
        assert_eq!(
            args(&["--page", "out.md"]),
            Ok(Args {
                check: false,
                page: Some(PathBuf::from("out.md"))
            })
        );
        assert_eq!(
            args(&["--bazel"]),
            Err("unknown argument --bazel".to_owned())
        );
    }

    #[test]
    fn check_fails_on_an_edited_file_and_leaves_it() {
        let path = dx_testing::scratch_dir("check").join("forwards.json");
        fs::write(&path, "[]\n").expect("write");
        let files = [(path.clone(), "[]\n".to_owned())];
        assert_eq!(sync(&files, true), Ok(()));
        fs::write(&path, "[{}]\n").expect("write");
        let error = sync(&files, true).expect_err("the file was edited");
        assert!(error.contains(&path.display().to_string()), "{error}");
        assert_eq!(fs::read_to_string(&path).expect("read"), "[{}]\n");
        sync(&files, false).expect("write mode rewrites the file");
        assert_eq!(sync(&files, true), Ok(()));
    }
}
