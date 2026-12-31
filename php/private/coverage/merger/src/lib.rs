use core::fmt::Write as _;
use dx_process_core::lifecycle::run_command_streamed;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{self, Command, ExitCode};

const DROPPED: [&str; 2] = ["vendor/", "external/"];

#[derive(Debug, PartialEq, Eq)]
struct Sources {
    above: PathBuf,
    dirs: Vec<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
struct Request {
    autoload: PathBuf,
    flags: Vec<OsString>,
    pcov: OsString,
    php: OsString,
    phpunit: OsString,
    rest: Vec<OsString>,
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
    let autoload = args.first()?;
    let pcov = args.get(1)?;
    let php = args.get(2)?;
    let tail = args.get(3..)?;
    let split = tail.iter().position(|arg| arg == "--")?;
    let (phpunit, rest) = tail.get(split.checked_add(1)?..)?.split_first()?;
    Some(Request {
        autoload: PathBuf::from(autoload),
        flags: tail.get(..split)?.to_vec(),
        pcov: pcov.clone(),
        php: php.clone(),
        phpunit: phpunit.clone(),
        rest: rest.to_vec(),
    })
}

fn joined(prefix: &str, value: &OsStr) -> OsString {
    let mut out = OsString::from(prefix);
    out.push(value);
    out
}

fn php_args(request: &Request, sources: &Sources, clover: &Path) -> Vec<OsString> {
    let mut args = request.flags.clone();
    args.extend([
        "-d".into(),
        joined("extension=", &request.pcov),
        "-d".into(),
        "pcov.enabled=1".into(),
        "-d".into(),
        joined("pcov.directory=", sources.above.as_os_str()),
        request.phpunit.clone(),
    ]);
    for dir in &sources.dirs {
        args.extend(["--coverage-filter".into(), dir.into()]);
    }
    args.extend(["--coverage-clover".into(), clover.into()]);
    args.extend(request.rest.iter().cloned());
    args
}

fn marker(tree: &Path) -> String {
    let name = tree.file_name().unwrap_or_default().to_string_lossy();
    format!("/{name}/")
}

fn real_tree(autoload: &Path) -> Result<PathBuf, String> {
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

fn common_ancestor(one: &Path, other: &Path) -> PathBuf {
    one.components()
        .zip(other.components())
        .take_while(|(left, right)| left == right)
        .map(|(component, _)| component)
        .collect()
}

fn sources_of(tree: &Path) -> Result<Sources, String> {
    let failed = |err: io::Error| format!("{}: {err}", tree.display());
    let mut linked = Vec::new();
    for entry in fs::read_dir(tree).map_err(failed)? {
        let path = entry.map_err(failed)?.path();
        let dropped = DROPPED.iter().any(|dir| path.ends_with(dir));
        if dropped || !path.is_dir() {
            continue;
        }
        let real = path
            .canonicalize()
            .map_err(|err| format!("{}: {err}", path.display()))?;
        let dir = dx_path::without_verbatim(&real);
        if !dir.starts_with(tree) {
            linked.push(dir);
        }
    }
    linked.sort_unstable();
    let above = linked.iter().fold(tree.to_path_buf(), |above, dir| {
        common_ancestor(&above, dir)
    });
    let mut dirs = vec![tree.to_path_buf()];
    dirs.extend(linked);
    Ok(Sources { above, dirs })
}

fn run(request: &Request) -> Result<u8, String> {
    let tree = real_tree(&request.autoload)?;
    let sources = sources_of(&tree)?;
    let scratch = env::var_os("TEST_TMPDIR").map_or_else(env::temp_dir, PathBuf::from);
    let clover = scratch.join(format!("clover.{}.xml", process::id()));
    let exit =
        run_command_streamed(Command::new(&request.php).args(php_args(request, &sources, &clover)))
            .map_err(|err| format!("cannot run {}: {err}", Path::new(&request.php).display()))?;
    let written = fs::metadata(&clover).is_ok_and(|meta| meta.len() > 0);
    let mut walk = sources.dirs.clone();
    while let Some(dir) = walk.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let kind = entry.file_type().map(|kind| (kind.is_dir(), kind.is_symlink()));
            drop(writeln!(io::stderr(), "PROBE entry {} {kind:?} {:?}", path.display(), fs::read_link(&path)));
            if path.is_dir() && !path.ends_with("vendor") {
                walk.push(path);
            }
        }
    }
    drop(writeln!(
        io::stderr(),
        "PROBE autoload={} tree={} sources={sources:?}\nPROBE args={:?}\nPROBE clover={}",
        request.autoload.display(),
        tree.display(),
        php_args(request, &sources, &clover),
        fs::read_to_string(&clover).unwrap_or_else(|err| err.to_string())
    ));
    if let Some(dir) = env::var_os("COVERAGE_DIR").filter(|value| written && !value.is_empty()) {
        let output = Path::new(&dir).join(format!("php.{}.dat", process::id()));
        convert(&clover, &output, &marker(&tree))?;
    }
    Ok(exit.byte())
}

#[inline]
#[must_use]
pub fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let Some(request) = request(&args) else {
        drop(writeln!(
            io::stderr(),
            "usage: coverage_run <vendor/autoload.php> <pcov> <php> [<php flag>...] -- <phpunit> [<argument>...]"
        ));
        return ExitCode::from(2);
    };
    match run(&request) {
        Ok(code) => ExitCode::from(code),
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
        let dir = dx_test_scratch::tempdir("coverage_run");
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

        let dir = dx_test_scratch::tempdir("coverage_run_tree");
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
        let resolved = real_tree(&linked.join("vendor").join("autoload.php"));
        let expected = real.canonicalize().unwrap();
        assert_eq!(resolved, Ok(expected));
    }

    #[test]
    fn a_tree_without_an_autoloader_is_an_error() {
        let error = real_tree(Path::new("no/such/t.php/vendor/autoload.php")).unwrap_err();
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
            "o/t.php/vendor/autoload.php pcov.so bin/php -n -d a=b -- phpunit.phar --bootstrap x T.php --filter y",
        ))
        .unwrap();
        assert_eq!(
            parsed.autoload,
            PathBuf::from("o/t.php/vendor/autoload.php")
        );
        assert_eq!(parsed.flags, words("-n -d a=b"));
        assert_eq!(parsed.phpunit, "phpunit.phar");
        assert_eq!(parsed.rest, words("--bootstrap x T.php --filter y"));
        assert_eq!(marker(Path::new("o/t.php")), "/t.php/");
    }

    #[test]
    fn folders_linked_out_of_the_tree_are_sources() {
        let dir = dx_test_scratch::tempdir("coverage_run_sources");
        let root = dx_path::without_verbatim(&dir.path().canonicalize().unwrap());
        let out = root.join("out").join("t.php");
        let tree = root.join("run").join("t.php");
        for made in [out.join("src"), out.join("vendor"), tree.join("lib")] {
            fs::create_dir_all(made).unwrap();
        }
        for name in ["src", "vendor"] {
            dx_os_sys_core::fs::link_dir(&out.join(name), &tree.join(name)).unwrap();
        }
        assert_eq!(
            sources_of(&tree),
            Ok(Sources {
                above: root,
                dirs: vec![tree, out.join("src")],
            })
        );
        assert_eq!(
            sources_of(&out),
            Ok(Sources {
                above: out.clone(),
                dirs: vec![out],
            })
        );
    }

    #[test]
    fn a_request_without_phpunit_is_rejected() {
        assert_eq!(
            request(&words("o/t.php/vendor/autoload.php pcov.so bin/php -n")),
            None
        );
        assert_eq!(
            request(&words("o/t.php/vendor/autoload.php pcov.so bin/php -n --")),
            None
        );
        assert_eq!(request(&words("o/t.php/vendor/autoload.php pcov.so")), None);
    }

    #[test]
    fn php_loads_pcov_on_the_tree_and_phpunit_writes_clover() {
        let parsed = request(&words(
            "o/t.php/vendor/autoload.php pcov.so bin/php -n -- phpunit.phar --bootstrap x T.php",
        ))
        .unwrap();
        assert_eq!(
            php_args(
                &parsed,
                &Sources {
                    above: PathBuf::from("/real"),
                    dirs: vec![
                        PathBuf::from("/real/run/t.php"),
                        PathBuf::from("/real/out/t.php/src"),
                    ],
                },
                Path::new("/scratch/c.xml")
            ),
            words(
                "-n -d extension=pcov.so -d pcov.enabled=1 -d pcov.directory=/real phpunit.phar --coverage-filter /real/run/t.php --coverage-filter /real/out/t.php/src --coverage-clover /scratch/c.xml --bootstrap x T.php"
            )
        );
    }
}
