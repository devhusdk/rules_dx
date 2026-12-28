use dx_path_resolve::Resolver;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const RECIPES: &str = "DX_PREBUILT_RECIPES";

fn plan(keys: &str, dir: &Path) -> Result<BTreeMap<PathBuf, String>, String> {
    let mut targets = BTreeMap::new();
    for key in keys.split_whitespace() {
        let name = key.rsplit('/').next().unwrap_or(key);
        if let Some(other) = targets.insert(dir.join(name), key.to_owned()) {
            return Err(format!("{key} and {other} both stage as {name}"));
        }
    }
    Ok(targets)
}

fn replace(source: &Path, target: &Path) -> io::Result<()> {
    match fs::remove_file(target) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
        _ => {}
    }
    fs::copy(source, target).map(drop)
}

fn run() -> Result<usize, String> {
    let dir = PathBuf::from(env::args_os().nth(1).ok_or("usage: stage <dir>")?);
    let keys = env::var(RECIPES).map_err(|err| format!("{RECIPES}: {err}"))?;
    let resolver = Resolver::for_process().map_err(|err| err.to_string())?;
    fs::create_dir_all(&dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    let targets = plan(&keys, &dir)?;
    for (target, key) in &targets {
        let source = resolver
            .lookup(key)
            .map_err(|err| format!("{key}: {err}"))?;
        replace(&source, target)
            .map_err(|err| format!("{} to {}: {err}", source.display(), target.display()))?;
    }
    Ok(targets.len())
}

fn main() -> ExitCode {
    if let Some(dir) = env::var_os("BUILD_WORKING_DIRECTORY")
        && let Err(err) = env::set_current_dir(&dir)
    {
        drop(writeln!(io::stderr(), "stage: {}: {err}", dir.display()));
        return ExitCode::FAILURE;
    }
    match run() {
        Ok(count) => {
            drop(writeln!(io::stdout(), "stage: copied {count} files"));
            ExitCode::SUCCESS
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "stage: {error}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::plan;
    use std::path::Path;

    #[test]
    fn each_recipe_output_stages_under_its_base_name() {
        let targets = plan(
            "_main/tools/prebuilt/a _main/tools/prebuilt/a.SOURCE\n",
            Path::new("out"),
        )
        .expect("plan");
        assert_eq!(
            targets.into_iter().collect::<Vec<_>>(),
            [
                (
                    Path::new("out").join("a"),
                    "_main/tools/prebuilt/a".to_owned()
                ),
                (
                    Path::new("out").join("a.SOURCE"),
                    "_main/tools/prebuilt/a.SOURCE".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn two_outputs_with_one_base_name_are_refused() {
        let error = plan("_main/x/a _main/y/a", Path::new("out")).expect_err("clash");
        assert_eq!(error, "_main/y/a and _main/x/a both stage as a");
    }
}
