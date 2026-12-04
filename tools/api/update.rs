mod forwards;
mod page;
mod snapshot;

use std::path::PathBuf;

const FORWARDS: &str = "api/forwards.json";

const RERUN: &str = "run `bazel run //tools/api:update` and commit the result";

#[derive(Debug, PartialEq)]
struct Args {
    check: bool,
    page: Option<PathBuf>,
}

fn parse_args(argv: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut args = Args {
        check: false,
        page: None,
    };
    let mut argv = argv;
    while let Some(arg) = argv.next() {
        match arg.as_str() {
            "--check" => args.check = true,
            "--page" => {
                args.page = Some(PathBuf::from(argv.next().ok_or("--page needs a path")?));
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(args)
}

fn sync(files: &[(PathBuf, String)], check: bool) -> Result<(), String> {
    if check {
        let stale: Vec<String> = files
            .iter()
            .filter(|(path, text)| std::fs::read_to_string(path).ok().as_ref() != Some(text))
            .map(|(path, _)| path.display().to_string())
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
    for (path, text) in files {
        std::fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = parse_args(std::env::args().skip(1))?;
    let root = if args.page.is_some() {
        PathBuf::from(".")
    } else {
        let root = std::env::var("BUILD_WORKSPACE_DIRECTORY")
            .map_err(|error| format!("run with `bazel run //tools/api:update`: {error}"))?;
        PathBuf::from(root)
    };
    let dir = root.join("api");
    let builds = |paths: Vec<String>| -> Result<Vec<(String, String)>, String> {
        paths
            .into_iter()
            .map(|path| {
                let file = root.join(&path);
                let text = std::fs::read_to_string(&file)
                    .map_err(|error| format!("{}: {error}", file.display()))?;
                Ok((snapshot::package_of(&path)?, text))
            })
            .collect()
    };
    let builds = snapshot::Builds {
        langs: builds(snapshot::lang_build_paths()?)?,
        commands: builds(snapshot::command_build_paths()?)?,
        packages: builds(snapshot::package_build_paths()?)?,
    };
    let runfiles = runfiles::Runfiles::create()?;
    let mut starlark = Vec::new();
    for key in std::env::var("DX_API_STARLARK")?.split_whitespace() {
        let file =
            runfiles::rlocation!(runfiles, key).ok_or(format!("{key} is not in the runfiles"))?;
        starlark
            .push(std::fs::read(&file).map_err(|error| format!("{}: {error}", file.display()))?);
    }
    let forwards_path = root.join(FORWARDS);
    let query = std::env::var("DX_API_FORWARDS_QUERY")?;
    let query =
        runfiles::rlocation!(runfiles, &query).ok_or(format!("{query} is not in the runfiles"))?;
    let query =
        std::fs::read_to_string(&query).map_err(|error| format!("{}: {error}", query.display()))?;
    let forwards = forwards::forwards_json(&query)?;
    let files = snapshot::render(&builds, &starlark, &forwards)?;
    let snapshot_file = |name: &str| files.get(name).ok_or(format!("the snapshot has no {name}"));
    let surface = page::render(
        snapshot_file("cli.json")?,
        snapshot_file("starlark.json")?,
        snapshot_file("labels.txt")?,
        snapshot_file("schemas.txt")?,
    )?;
    if let Some(out) = &args.page {
        std::fs::write(out, surface).map_err(|error| format!("{}: {error}", out.display()))?;
        return Ok(());
    }
    let schemas = dir.join("schemas.txt");
    let checked_in = match std::fs::read_to_string(&schemas) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("{}: {error}", schemas.display()).into()),
    };
    let problems = snapshot::unbumped_schemas(&checked_in, &snapshot::schemas_txt());
    if !problems.is_empty() {
        return Err(problems.join("\n").into());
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
        std::fs::write(&path, "[]\n").expect("write");
        let files = [(path.clone(), "[]\n".to_owned())];
        assert_eq!(sync(&files, true), Ok(()));
        std::fs::write(&path, "[{}]\n").expect("write");
        let error = sync(&files, true).expect_err("the file was edited");
        assert!(error.contains(&path.display().to_string()), "{error}");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "[{}]\n");
        sync(&files, false).expect("write mode rewrites the file");
        assert_eq!(sync(&files, true), Ok(()));
    }
}
