#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::fmt::Write as _;
use dx_process_core::lifecycle::{self, CleanupBudget, EnvPolicy, StreamOutcome, StreamSpec};
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode};

const DROPPED: [&str; 2] = ["vendor/", "external/"];

#[derive(Debug, PartialEq, Eq)]
struct Request {
    flags: Vec<OsString>,
    pcov: OsString,
    php: OsString,
    phpunit: OsString,
    rest: Vec<OsString>,
    tree: PathBuf,
}

fn rebase(lcov: &str, marker: &str) -> String {
    let mut out = String::new();
    let mut keep = false;
    for line in lcov.lines() {
        if let Some(source) = line.strip_prefix("SF:") {
            let normalized = source.replace('\\', "/");
            let relative = normalized
                .split_once(marker)
                .map(|(_, below)| below)
                .filter(|below| !DROPPED.iter().any(|dir| below.starts_with(dir)));
            keep = relative.is_some();
            if let Some(below) = relative {
                let _written = writeln!(out, "SF:{below}");
            }
            continue;
        }
        if keep {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn convert(clover: &Path, output: &Path, marker: &str) -> Result<(), String> {
    let xml =
        fs::read_to_string(clover).map_err(|err| format!("read {}: {err}", clover.display()))?;
    let lcov =
        dx_lcov::clover_to_lcov(&xml).map_err(|err| format!("{}: {err}", clover.display()))?;
    fs::write(output, rebase(&lcov, marker))
        .map_err(|err| format!("write {}: {err}", output.display()))
}

fn request(args: &[OsString]) -> Option<Request> {
    let tree = args.first()?;
    let pcov = args.get(1)?;
    let php = args.get(2)?;
    let tail = args.get(3..)?;
    let split = tail.iter().position(|arg| arg == "--")?;
    let (phpunit, rest) = tail.get(split.checked_add(1)?..)?.split_first()?;
    Some(Request {
        flags: tail.get(..split)?.to_vec(),
        pcov: pcov.clone(),
        php: php.clone(),
        phpunit: phpunit.clone(),
        rest: rest.to_vec(),
        tree: PathBuf::from(tree),
    })
}

fn joined(prefix: &str, value: &OsStr) -> OsString {
    let mut out = OsString::from(prefix);
    out.push(value);
    out
}

fn php_args(request: &Request, tree: &Path, clover: &Path) -> Vec<OsString> {
    let mut args = request.flags.clone();
    args.extend([
        "-d".into(),
        joined("extension=", &request.pcov),
        "-d".into(),
        "pcov.enabled=1".into(),
        "-d".into(),
        joined("pcov.directory=", tree.as_os_str()),
        request.phpunit.clone(),
        "--coverage-filter".into(),
        tree.into(),
        "--coverage-clover".into(),
        clover.into(),
    ]);
    args.extend(request.rest.iter().cloned());
    args
}

fn marker(tree: &Path) -> String {
    let name = tree.file_name().unwrap_or_default().to_string_lossy();
    format!("/{name}/")
}

fn real_tree(tree: &Path) -> Result<PathBuf, String> {
    let autoload = tree.join("vendor").join("autoload.php");
    let resolved = autoload
        .canonicalize()
        .map_err(|err| format!("{}: {err}", autoload.display()))?;
    tree_above(&resolved)
}

fn tree_above(autoload: &Path) -> Result<PathBuf, String> {
    autoload
        .parent()
        .and_then(Path::parent)
        .map(dx_path::without_verbatim)
        .ok_or_else(|| format!("{}: no tree above it", autoload.display()))
}

fn run(request: &Request) -> Result<i32, String> {
    let tree = real_tree(&request.tree)?;
    let scratch = env::var_os("TEST_TMPDIR").map_or_else(env::temp_dir, PathBuf::from);
    let clover = scratch.join(format!("clover.{}.xml", process::id()));
    let argv = std::iter::once(request.php.clone())
        .chain(php_args(request, &tree, &clover))
        .collect();
    let cwd = env::current_dir().map_err(|err| format!("no working directory: {err}"))?;
    let spec = StreamSpec::new(
        argv,
        cwd,
        EnvPolicy::Inherited { extra: Vec::new() },
        lifecycle::stream_group(),
    );
    let outcome = lifecycle::run_streamed(spec, CleanupBudget::STANDARD, &|| None)
        .map_err(|err| format!("cannot run {}: {err}", Path::new(&request.php).display()))?;
    let written = fs::metadata(&clover).is_ok_and(|meta| meta.len() > 0);
    if let Some(output) =
        env::var_os("COVERAGE_OUTPUT_FILE").filter(|value| written && !value.is_empty())
    {
        convert(&clover, Path::new(&output), &marker(&request.tree))?;
    }
    Ok(match outcome {
        StreamOutcome::Exited(exit) => exit.code().unwrap_or(1),
        _ => 1,
    })
}

#[inline]
#[must_use]
pub fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let Some(request) = request(&args) else {
        drop(writeln!(
            io::stderr(),
            "usage: coverage_run <tree> <pcov> <php> [<php flag>...] -- <phpunit> [<argument>...]"
        ));
        return ExitCode::from(2);
    };
    match run(&request) {
        Ok(code) => ExitCode::from(u8::try_from(code & 0xff).unwrap_or(1)),
        Err(err) => {
            drop(writeln!(io::stderr(), "coverage_run: {err}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LCOV: &str = "SF:/o/x/t.php/app/A.php\nDA:1,2\nLF:1\nLH:1\nend_of_record\nSF:/o/x/t.php/vendor/autoload.php\nDA:1,1\nend_of_record\nSF:/o/x/t.php/external/dep+/B.php\nDA:1,1\nend_of_record\nSF:/usr/phpunit.phar\nDA:1,1\nend_of_record\n";

    #[test]
    fn keeps_sources_below_the_tree() {
        assert_eq!(
            rebase(LCOV, "/t.php/"),
            "SF:app/A.php\nDA:1,2\nLF:1\nLH:1\nend_of_record\n"
        );
    }

    #[test]
    fn windows_source_paths_match_the_tree() {
        assert_eq!(
            rebase(
                "SF:C:\\o\\t.php\\app\\A.php\nDA:1,1\nend_of_record\n",
                "/t.php/"
            ),
            "SF:app/A.php\nDA:1,1\nend_of_record\n"
        );
    }

    #[test]
    fn a_verbatim_tree_loses_its_prefix() {
        let above = |tree: &str| {
            tree_above(&Path::new(tree).join("vendor").join("autoload.php")).expect("tree")
        };
        assert_eq!(above(r"\\?\C:\o\t.php"), PathBuf::from(r"C:\o\t.php"));
        assert_eq!(above(r"\\?\UNC\h\s\t.php"), PathBuf::from(r"\\h\s\t.php"));
        assert_eq!(above("/o/t.php"), PathBuf::from("/o/t.php"));
        let error = tree_above(Path::new("autoload.php")).unwrap_err();
        assert_eq!(error, "autoload.php: no tree above it");
    }

    #[test]
    fn an_unknown_tree_keeps_nothing() {
        assert_eq!(rebase(LCOV, "/other.php/"), "");
    }

    #[test]
    fn converts_a_clover_report_on_disk() {
        let dir = dx_test_scratch::scratch("coverage_run").unwrap();
        let clover = dir.path().join("clover.xml");
        let out = dir.path().join("out.lcov");
        fs::write(
            &clover,
            "<coverage><project><file name=\"/o/t.php/app/A.php\"><line num=\"3\" type=\"stmt\" count=\"1\"/></file></project></coverage>",
        )
        .unwrap();
        convert(&clover, &out, "/t.php/").unwrap();
        let text = fs::read_to_string(&out).unwrap();
        assert_eq!(text, "SF:app/A.php\nDA:3,1\nLF:1\nLH:1\nend_of_record\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_tree_of_linked_files_resolves_to_where_the_files_live() {
        use std::os::unix::fs::symlink;

        let dir = dx_test_scratch::scratch("coverage_run_tree").unwrap();
        let real = dir.path().join("out").join("t.php");
        let linked = dir.path().join("runfiles").join("t.php");
        fs::create_dir_all(real.join("vendor")).unwrap();
        fs::create_dir_all(linked.join("vendor")).unwrap();
        fs::write(real.join("vendor").join("autoload.php"), "<?php\n").unwrap();
        symlink(
            real.join("vendor").join("autoload.php"),
            linked.join("vendor").join("autoload.php"),
        )
        .unwrap();
        let resolved = real_tree(&linked);
        let expected = real.canonicalize().unwrap();
        assert_eq!(resolved, Ok(expected));
    }

    #[test]
    fn a_tree_without_an_autoloader_is_an_error() {
        let error = real_tree(Path::new("no/such/t.php")).unwrap_err();
        assert!(error.contains("autoload.php"), "{error}");
    }

    #[test]
    fn a_missing_report_is_an_error() {
        let error = convert(
            Path::new("no/such/clover.xml"),
            Path::new("out.lcov"),
            "/t.php/",
        )
        .unwrap_err();
        assert!(error.contains("no/such/clover.xml"), "{error}");
    }

    fn words(text: &str) -> Vec<OsString> {
        text.split(' ').map(OsString::from).collect()
    }

    #[test]
    fn splits_the_php_flags_from_the_phpunit_arguments() {
        let parsed = request(&words(
            "o/t.php pcov.so bin/php -n -d a=b -- phpunit.phar --bootstrap x T.php --filter y",
        ))
        .unwrap();
        assert_eq!(parsed.tree, PathBuf::from("o/t.php"));
        assert_eq!(parsed.flags, words("-n -d a=b"));
        assert_eq!(parsed.phpunit, "phpunit.phar");
        assert_eq!(parsed.rest, words("--bootstrap x T.php --filter y"));
        assert_eq!(marker(&parsed.tree), "/t.php/");
    }

    #[test]
    fn a_request_without_phpunit_is_rejected() {
        assert_eq!(request(&words("o/t.php pcov.so bin/php -n")), None);
        assert_eq!(request(&words("o/t.php pcov.so bin/php -n --")), None);
        assert_eq!(request(&words("o/t.php pcov.so")), None);
    }

    #[test]
    fn php_loads_pcov_on_the_tree_and_phpunit_writes_clover() {
        let parsed = request(&words(
            "o/t.php pcov.so bin/php -n -- phpunit.phar --bootstrap x T.php",
        ))
        .unwrap();
        assert_eq!(
            php_args(
                &parsed,
                Path::new("/real/t.php"),
                Path::new("/scratch/c.xml")
            ),
            words(
                "-n -d extension=pcov.so -d pcov.enabled=1 -d pcov.directory=/real/t.php phpunit.phar --coverage-filter /real/t.php --coverage-clover /scratch/c.xml --bootstrap x T.php"
            )
        );
    }
}
