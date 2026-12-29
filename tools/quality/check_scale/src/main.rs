extern crate alloc;

mod generate;
mod report;
mod run;

use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use generate::{Mix, TARGETS_PER_PACKAGE};
use report::{Report, Setup, compare};
use run::Runner;

const USAGE: &str = "usage: check_scale --record REPORT TARGETS go|java|mixed|mixed_files HEAP_MB [-- BAZEL_OPTION...] | --compare BEFORE AFTER. It measures the checkout it is run from, in a scratch directory next to REPORT: a cold build, a build without a change, and a build after an edit of a file without dependents and of the file with the most. TARGETS is even. A mix keeps its languages, because another one moves every package and edit: a new language gets a new mix. Compare only reports of one machine.";

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let caller = dx_host_env::caller_dir(|name| env::var_os(name));
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let text = match words.as_slice() {
        ["--record", report, targets, mix, heap_mb] => record(
            &caller.join(report),
            setup(targets, mix, heap_mb, &[]).ok_or(USAGE)?,
        )?,
        [
            "--record",
            report,
            targets,
            mix,
            heap_mb,
            "--",
            options @ ..,
        ] => record(
            &caller.join(report),
            setup(targets, mix, heap_mb, options).ok_or(USAGE)?,
        )?,
        ["--compare", before, after] => {
            compare(&read(&caller.join(before))?, &read(&caller.join(after))?)?
        }
        _ => return Err(USAGE.to_owned()),
    };
    io::stdout()
        .write_all(text.as_bytes())
        .map_err(|error| format!("writing stdout: {error}"))
}

fn setup(targets: &str, mix: &str, heap_mb: &str, options: &[&str]) -> Option<Setup> {
    let targets: usize = targets.parse().ok()?;
    (targets > 0 && targets.is_multiple_of(TARGETS_PER_PACKAGE)).then_some(())?;
    Some(Setup {
        targets,
        mix: Mix::parse(mix)?,
        heap_mb: heap_mb.parse().ok()?,
        bazel_options: options.iter().map(|&option| option.to_owned()).collect(),
    })
}

fn record(target: &Path, setup: Setup) -> Result<String, String> {
    let rules_dx = env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .ok_or("run this with `bazel run`")?;
    let scratch = target.parent().ok_or("the report needs a directory")?;
    let json = Runner {
        bazel: PathBuf::from(dx_process_core::launcher_argv0()),
        rules_dx,
        scratch: scratch.to_owned(),
    }
    .run(setup)?
    .json()?;
    dx_atomic_fs::write_user_file(target, json.as_bytes())
        .map_err(|error| format!("cannot write {}: {error}", target.display()))?;
    Ok(json)
}

fn read(path: &Path) -> Result<Report, String> {
    fs::read_to_string(path)
        .map_err(|error| error.to_string())
        .and_then(|text| serde_json::from_str(&text).map_err(|error| error.to_string()))
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::setup;
    use crate::generate::Mix;
    use crate::report::Setup;

    #[test]
    fn a_setup_needs_an_even_size_a_known_mix_and_a_heap() {
        assert_eq!(
            setup("200", "mixed", "4096", &["--nobuild"]),
            Some(Setup {
                targets: 200,
                mix: Mix::Mixed,
                heap_mb: 4096,
                bazel_options: vec!["--nobuild".to_owned()],
            })
        );
        for (targets, mix, heap_mb) in [
            ("0", "go", "4096"),
            ("201", "go", "4096"),
            ("many", "go", "4096"),
            ("200", "cobol", "4096"),
            ("200", "go", "4g"),
        ] {
            assert_eq!(setup(targets, mix, heap_mb, &[]), None);
        }
    }
}
