#![deny(clippy::indexing_slicing, clippy::string_slice)]

mod lst;

use dx_process_core::lifecycle::{self, CleanupBudget, EnvPolicy, StreamOutcome, StreamSpec};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode};

fn runfiles_root() -> Option<PathBuf> {
    env::var_os("RUNFILES_DIR")
        .or_else(|| env::var_os("TEST_SRCDIR"))
        .map(PathBuf::from)
}

fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('b') | None => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

fn manifest_target(text: &str, rlocation: &str) -> Option<PathBuf> {
    text.lines().find_map(|line| {
        let (key, target) = if let Some(escaped) = line.strip_prefix(' ') {
            let (key, target) = escaped.split_once(' ')?;
            (unescape(key), unescape(target))
        } else {
            let (key, target) = line.split_once(' ')?;
            (key.to_owned(), target.to_owned())
        };
        (key == rlocation).then(|| PathBuf::from(target))
    })
}

fn manifest_lookup(rlocation: &str) -> Option<PathBuf> {
    let manifest = env::var_os("RUNFILES_MANIFEST_FILE")?;
    let text = fs::read_to_string(manifest).ok()?;
    manifest_target(&text, rlocation)
}

fn resolve(rlocation: &str) -> Result<PathBuf, String> {
    if let Some(path) = runfiles_root()
        .map(|root| root.join(rlocation))
        .filter(|path| path.exists())
    {
        return Ok(path);
    }
    manifest_lookup(rlocation).ok_or_else(|| format!("{rlocation} is not in the runfiles"))
}

fn lcov_of(dir: &Path) -> String {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map(|items| {
            items
                .filter_map(|entry| entry.ok().map(|found| found.path()))
                .filter(|path| path.extension().is_some_and(|ext| ext == "lst"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
        .iter()
        .filter_map(|path| fs::read_to_string(path).ok())
        .filter_map(|text| lst::lst_to_lcov(&text))
        .collect()
}

fn run() -> Result<i32, String> {
    let upstream_name = env::var("DX_D_COVERAGE_UPSTREAM")
        .map_err(|err| format!("DX_D_COVERAGE_UPSTREAM is not set: {err}"))?;
    let upstream = resolve(&upstream_name)?;
    let mut args: Vec<String> = env::args().skip(1).collect();
    let coverage_dir = env::var_os("COVERAGE_DIR").map(PathBuf::from);
    let lst_dir = env::var_os("TEST_TMPDIR")
        .map_or_else(env::temp_dir, PathBuf::from)
        .join("dx_d_lst");
    if coverage_dir.is_some() {
        fs::create_dir_all(&lst_dir)
            .map_err(|err| format!("cannot create {}: {err}", lst_dir.display()))?;
        args.push(format!(
            "--DRT-covopt=dstpath:{} merge:0",
            lst_dir.display()
        ));
    }
    let command_line = std::iter::once(upstream.as_os_str().to_owned())
        .chain(args.iter().map(OsString::from))
        .collect();
    let cwd = env::current_dir().map_err(|err| format!("no working directory: {err}"))?;
    let spec = StreamSpec::new(
        command_line,
        cwd,
        EnvPolicy::Inherited { extra: Vec::new() },
        lifecycle::stream_group(),
    );
    let outcome = lifecycle::run_streamed(spec, CleanupBudget::STANDARD, &|| None)
        .map_err(|err| format!("cannot run {}: {err}", upstream.display()))?;
    if let Some(dir) = coverage_dir {
        let dat = dir.join("d.dat");
        fs::write(&dat, lcov_of(&lst_dir))
            .map_err(|err| format!("cannot write {}: {err}", dat.display()))?;
    }
    Ok(match outcome {
        StreamOutcome::Exited(exit) => exit.code().unwrap_or(1),
        _ => 1,
    })
}

#[inline]
#[must_use]
pub fn main() -> ExitCode {
    let code = run().unwrap_or_else(|message| {
        drop(writeln!(io::stderr(), "dx: {message}"));
        1i32
    });
    process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_manifest_lines_split_on_the_first_space() {
        let text = "_main/bin/test /out/bin/my test\n_main/other /out/other\n";
        assert_eq!(
            manifest_target(text, "_main/bin/test"),
            Some(PathBuf::from("/out/bin/my test"))
        );
    }

    #[test]
    fn escaped_manifest_lines_unescape_key_and_target() {
        let text = " _main/my\\sdir/test C:\\bout\\bmy dir\\btest\n";
        assert_eq!(
            manifest_target(text, "_main/my dir/test"),
            Some(PathBuf::from("C:\\out\\my dir\\test"))
        );
        assert_eq!(manifest_target(text, "_main/my\\sdir/test"), None);
    }
}
