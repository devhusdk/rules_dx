use dx_adopt::dependency_sets::{DependencySet, MODULE_BAZEL, cabal_packages, discover};
use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

fn names_of(set: &DependencySet) -> impl Iterator<Item = &str> {
    let hub = dx_families::hub(set.ecosystem.name());
    set.manifests
        .iter()
        .chain(&set.locks)
        .chain(set.ecosystem.alt_manifests())
        .chain(set.ecosystem.alt_lockfiles())
        .chain(hub.map(|found| &found.manifest))
        .chain(hub.and_then(|found| found.lock.as_ref()))
        .chain(hub.and_then(|found| found.state.as_ref()))
        .map(|file| {
            file.rsplit_once('/')
                .map_or(file.as_str(), |(_, name)| name)
        })
}

fn set_files(module: &str) -> Result<String, String> {
    let absent = |_: &str| Err(io::ErrorKind::NotFound.into());
    let registry = discover(module, &absent)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("{MODULE_BAZEL} has no dependency set"))?;
    let packages = registry
        .sets
        .iter()
        .filter_map(cabal_packages)
        .map(|files| format!("/{files}"));
    let names: BTreeSet<String> = registry
        .sets
        .iter()
        .flat_map(names_of)
        .filter(|name| *name != MODULE_BAZEL)
        .map(str::to_owned)
        .chain(packages)
        .collect();
    Ok(names
        .iter()
        .flat_map(|name| [name.as_str(), "\n"])
        .collect())
}

fn run(args: &[PathBuf]) -> Result<(), String> {
    let [module, out] = args else {
        return Err("usage: update_set_files <MODULE.bazel> <out>".to_owned());
    };
    let text =
        fs::read_to_string(module).map_err(|error| format!("{}: {error}", module.display()))?;
    fs::write(out, set_files(&text)?).map_err(|error| format!("{}: {error}", out.display()))
}

fn main() -> ExitCode {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _written = writeln!(io::stderr(), "update_set_files: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::set_files;

    #[test]
    fn a_set_brings_its_files_and_the_other_files_of_its_ecosystem() {
        let files = set_files(
            r#"hex = use_extension("//elixir:extensions.bzl", "hex")
hex.lock(name = "deps", lock = "//app:own.lock.json")
"#,
        )
        .expect("a set");
        assert_eq!(
            files,
            "hex.lock.json\nmix.exs\nmix.lock\nown.lock.json\nrebar.config\nrebar.lock\n"
        );
    }

    #[test]
    fn a_cabal_set_brings_the_cabal_files_of_its_own_directory() {
        let files = set_files(
            r#"cabal = use_extension("//haskell:extensions.bzl", "cabal")
cabal.lock(name = "root", lock = "//:cabal.lock.json")
cabal.lock(name = "tool", lock = "//app/tool:cabal.lock.json")
"#,
        )
        .expect("two sets");
        let packages: Vec<&str> = files.lines().filter(|name| name.starts_with('/')).collect();
        assert_eq!(packages, ["/*.cabal", "/app/tool/*.cabal"]);
    }

    #[test]
    fn a_module_without_a_set_is_an_error() {
        let _error = set_files("").expect_err("no set");
    }
}
