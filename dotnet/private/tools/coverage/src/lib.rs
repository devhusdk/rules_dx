#![deny(clippy::indexing_slicing, clippy::string_slice)]
mod lcov;
mod plan;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_config() {
        let config = parse_config(
            "workspace\t_main\nupstream\t_main/p/t.sh\ncoverlet\tpaket/tool.sh\ntest_assembly\t_main/p/t.dll\ninstrument\t_main/p/a.dll\ninstrument\t_main/p/b.dll\n",
        )
        .unwrap();
        assert_eq!(config.workspace, "_main");
        assert_eq!(config.instrument, vec!["_main/p/a.dll", "_main/p/b.dll"]);
    }

    #[test]
    fn an_unusable_config_names_its_key_or_line() {
        for (text, wanted) in [
            ("workspace\t_main\n", "config is missing upstream"),
            ("workspace\t\n", "config is missing workspace"),
            ("bogus\tx\n", "unknown config key: bogus"),
            ("no tab\n", "malformed config line: no tab"),
        ] {
            assert_eq!(parse_config(text), Err(wanted.to_owned()), "{text:?}");
        }
    }

    #[test]
    fn builds_coverlet_args_with_spaces() {
        let dirs = vec!["/m/_main/p/lib dir".to_owned()];
        let names = vec!["greeter_lib".to_owned()];
        let target_args = vec!["--filter".to_owned(), "a b".to_owned(), "q\"x".to_owned()];
        let args = coverlet_args(&CoverletRun {
            test_assembly: "/m/_main/p/t.dll",
            target: "/m/_main/p/t.sh",
            include_dirs: &dirs,
            include_names: &names,
            include_test_assembly: true,
            output: "/tmp/x/coverage.info",
            target_args: &target_args,
        });
        assert_eq!(
            args,
            vec![
                "/m/_main/p/t.dll",
                "--target",
                "/m/_main/p/t.sh",
                "--format",
                "lcov",
                "--output",
                "/tmp/x/coverage.info",
                "--targetargs",
                "--filter \"a b\" \"q\\\"x\"",
                "--include-directory",
                "/m/_main/p/lib dir",
                "--include",
                "[greeter_lib]*",
                "--include-test-assembly",
            ]
        );
    }

    #[test]
    fn omits_optional_coverlet_args() {
        let args = coverlet_args(&CoverletRun {
            test_assembly: "t.dll",
            target: "t.sh",
            include_dirs: &[],
            include_names: &[],
            include_test_assembly: false,
            output: "o.info",
            target_args: &[],
        });
        assert_eq!(
            args,
            [
                "t.dll", "--target", "t.sh", "--format", "lcov", "--output", "o.info"
            ]
        );
    }

    #[test]
    fn quotes_target_args_by_windows_command_line_rules() {
        assert_eq!(quote_arg(""), "\"\"");
        assert_eq!(quote_arg("C:\\x\\y"), "C:\\x\\y");
        assert_eq!(
            quote_arg("C:\\Program Files\\x"),
            "\"C:\\Program Files\\x\""
        );
        assert_eq!(quote_arg("C:\\my dir\\"), "\"C:\\my dir\\\\\"");
        assert_eq!(quote_arg("a\\\"b"), "\"a\\\\\\\"b\"");
    }

    #[cfg(unix)]
    #[test]
    fn owner_only_dir_drops_group_and_other_access() {
        use std::os::unix::fs::PermissionsExt as _;
        let scratch = dx_test_scratch::tempdir("owner_only");
        let dir = scratch.path().join("home");
        owner_only_dir(&dir).unwrap();
        owner_only_dir(&dir).unwrap();
        let mode = fs::metadata(&dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, 0o700);
    }

    #[test]
    fn manifest_root_flips_separators_only_on_windows() {
        assert_eq!(manifest_root(r"C:\a\b", Os::Windows), "C:/a/b");
        assert_eq!(manifest_root(r"/a\b", Os::Linux), r"/a\b");
        assert_eq!(manifest_root(r"/a\b", Os::Macos), r"/a\b");
    }

    #[test]
    fn mirror_writes_manifest_inside_and_beside_root() {
        let scratch = dx_test_scratch::tempdir("mirror");
        let base = scratch.path();
        let root = base.join("runfiles");
        let entries = [Entry {
            rlocation: "_main/a.txt".to_owned(),
            target: None,
        }];
        build_mirror(&root, &entries, &BTreeSet::new()).unwrap();
        let inside = fs::read_to_string(root.join("MANIFEST")).unwrap();
        let beside = fs::read_to_string(base.join("runfiles_manifest")).unwrap();
        assert_eq!(inside, beside);
        assert!(inside.starts_with("_main/a.txt "), "{inside}");
    }

    fn mirror(base: &Path, assemblies: &[String]) -> io::Result<PathBuf> {
        let mut listed = Runfiles::default();
        list_folder(&base.join("runfiles"), "", &mut listed)?;
        let copies = plan::copy_set(&listed.entries, assemblies);
        let root = base.join("mirror");
        build_mirror(&root, &listed.entries, &copies)?;
        link_not_utf8(&root, listed.not_utf8)?;
        Ok(root)
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_link_no_assembly_needs_stays_a_link_in_the_mirror() {
        let scratch = dx_test_scratch::tempdir("dangling");
        let base = scratch.path();
        dx_test_scratch::write_file(base, "runfiles/_main/p/t.dll", "assembly");
        let gone = base.join("gone");
        std::os::unix::fs::symlink(&gone, base.join("runfiles/_main/p/data")).unwrap();
        let root = mirror(base, &["_main/p/t.dll".to_owned()]).unwrap();
        let data = fs::read_link(root.join("_main/p/data")).unwrap();
        assert_eq!(fs::read_link(data).unwrap(), gone);
        assert_eq!(
            fs::read_to_string(root.join("_main/p/t.dll")).unwrap(),
            "assembly"
        );
    }

    #[test]
    fn names_that_are_not_utf8_keep_their_place_in_the_mirror() {
        let scratch = dx_test_scratch::tempdir("not_utf8");
        let base = scratch.path();
        let runfiles = base.join("runfiles");
        let package = runfiles.join("_main/p");
        fs::create_dir_all(&package).unwrap();
        let file =
            dx_test_scratch::create_non_utf8(&package, "f", ".txt", |path| fs::write(path, "file"))
                .unwrap();
        let folder = dx_test_scratch::create_non_utf8(&package, "d", "", |path| {
            fs::create_dir_all(path)?;
            fs::write(path.join("inner.txt"), "inner")
        })
        .unwrap();
        let root = mirror(base, &[]).unwrap();
        for (path, text) in [(file, "file"), (folder.join("inner.txt"), "inner")] {
            let place = root.join(path.strip_prefix(&runfiles).unwrap());
            assert_eq!(fs::read_to_string(place).unwrap(), text);
        }
    }

    #[test]
    fn an_assembly_that_cannot_be_read_is_named_in_the_error() {
        let scratch = dx_test_scratch::tempdir("unreadable");
        let base = scratch.path();
        let assembly = base.join("gone").join("t.dll");
        let entries = [Entry {
            rlocation: "_main/p/t.dll".to_owned(),
            target: Some(assembly.to_string_lossy().into_owned()),
        }];
        let copies = plan::copy_set(&entries, &["_main/p/t.dll".to_owned()]);
        let error = build_mirror(&base.join("mirror"), &entries, &copies).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(
            error.to_string().contains(&*assembly.to_string_lossy()),
            "{error}"
        );
    }

    #[test]
    fn a_runfiles_folder_that_cannot_be_listed_is_named_in_the_error() {
        let scratch = dx_test_scratch::tempdir("unlisted");
        let error = mirror(scratch.path(), &[]).unwrap_err();
        let folder = scratch.path().join("runfiles");
        assert!(
            error.to_string().contains(&*folder.to_string_lossy()),
            "{error}"
        );
    }

    #[test]
    fn maps_exit_codes() {
        assert_eq!(outcome(0), Outcome::Passed);
        assert_eq!(outcome(1), Outcome::TestsFailed(1));
        assert_eq!(outcome(2), Outcome::TestsFailed(2));
        assert_eq!(outcome(101), Outcome::CoverletFailed(101));
    }

    #[cfg(unix)]
    mod launched {
        use super::*;
        use dx_testing::CommandExt as _;
        use std::process::Output;

        const LAUNCHER: &str = "DX_COVERLET_TEST_LAUNCHER";

        const FAKE_COVERLET: &str = r#"#!/bin/sh
printf 'instrumented' >> "$RUNFILES_DIR/_main/p/lib.dll"
while [ "$1" != --output ]; do shift; done
printf "$DX_FAKE_REPORT" "$RUNFILES_DIR/_main" > "$2"
exit "$DX_FAKE_EXIT"
"#;

        const REPORT: &str =
            "SF:%s/p/A.cs\nDA:3,1\nend_of_record\nSF:/usr/src/B.cs\nDA:1,1\nend_of_record\n";

        const COVERED: &str = "SF:p/A.cs\nDA:3,1\nend_of_record\n";

        #[test]
        fn as_the_launcher() {
            if env::var_os(LAUNCHER).is_some() {
                let _code = main();
            }
        }

        fn launch(dir: &Path, envs: &[(&str, &str)]) -> Output {
            let files = dir.join("files/_main/p");
            dx_testing::executable_script(&dir.join("files/coverlet/tool.sh"), FAKE_COVERLET);
            dx_testing::executable_script(&files.join("t.sh"), "#!/bin/sh\nexit 7\n");
            dx_testing::write(&files.join("t.dll"), "test");
            dx_testing::write(&files.join("lib.dll"), "library");
            dx_testing::write(
                &files.join("t.coverlet"),
                "workspace\t_main\nupstream\t_main/p/t.sh\ncoverlet\tcoverlet/tool.sh\ntest_assembly\t_main/p/t.dll\ninstrument\t_main/p/lib.dll\n",
            );
            Command::new(env::current_exe().unwrap())
                .args(["tests::launched::as_the_launcher", "--exact"])
                .env_remove("COVERAGE_DIR")
                .env_remove("RUNFILES_MANIFEST_FILE")
                .env_remove("VERBOSE_COVERAGE")
                .env(LAUNCHER, "1")
                .env("DX_COVERLET_CONFIG", "_main/p/t.coverlet")
                .env("RUNFILES_DIR", dir.join("files"))
                .env("TEST_TMPDIR", dir.join("tmp"))
                .envs(envs.iter().copied())
                .run_output()
                .unwrap()
        }

        #[test]
        fn the_report_and_the_exit_code_follow_coverlet() {
            for (case, exit, report, code, error, covered) in [
                ("passed", "0", REPORT, 0, "", Some(COVERED)),
                ("a test failed", "1", REPORT, 1, "", Some(COVERED)),
                (
                    "coverlet failed",
                    "101",
                    REPORT,
                    101,
                    "dx: coverlet failed\n",
                    None,
                ),
                (
                    "nothing covered",
                    "0",
                    "",
                    1,
                    "dx: coverlet wrote no SF: records for _main/p/lib.dll\n",
                    Some(""),
                ),
            ] {
                let scratch = dx_test_scratch::tempdir("coverlet");
                let dir = scratch.path();
                let coverage = dir.join("coverage");
                let output = launch(
                    dir,
                    &[
                        ("COVERAGE_DIR", &*coverage.to_string_lossy()),
                        ("DX_FAKE_EXIT", exit),
                        ("DX_FAKE_REPORT", report),
                    ],
                );
                assert_eq!(output.status.code(), Some(code), "{case}: {output:?}");
                assert_eq!(String::from_utf8_lossy(&output.stderr), error, "{case}");
                assert_eq!(
                    fs::read_to_string(coverage.join("coverlet.dat"))
                        .ok()
                        .as_deref(),
                    covered,
                    "{case}"
                );
                assert_eq!(
                    dx_testing::read(&dir.join("files/_main/p/lib.dll")),
                    "library",
                    "{case}: coverlet instruments a copy"
                );
            }
        }

        #[test]
        fn a_run_without_coverage_is_the_test_itself() {
            let scratch = dx_test_scratch::tempdir("coverlet_off");
            let output = launch(scratch.path(), &[]);
            assert_eq!(output.status.code(), Some(7), "{output:?}");
            assert!(!scratch.path().join("tmp").exists());
        }
    }
}

extern crate alloc;
use alloc::collections::BTreeSet;
use dx_path::host::Os;
use dx_process_core::lifecycle::run_command_streamed;
use std::env;
use std::fs::{self, DirEntry, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{self, Command};

use plan::Entry;
use std::process::ExitCode;

const COVERLET_FAILED: i32 = 101;

#[derive(Debug, Default, PartialEq, Eq)]
struct Config {
    coverlet: String,
    instrument: Vec<String>,
    test_assembly: String,
    upstream: String,
    workspace: String,
}

struct CoverletRun<'run> {
    include_dirs: &'run [String],
    include_names: &'run [String],
    include_test_assembly: bool,
    output: &'run str,
    target: &'run str,
    target_args: &'run [String],
    test_assembly: &'run str,
}

#[derive(Debug, Default)]
struct Runfiles {
    entries: Vec<Entry>,
    not_utf8: Vec<(PathBuf, PathBuf)>,
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    CoverletFailed(i32),
    Passed,
    TestsFailed(i32),
}

fn parse_config(text: &str) -> Result<Config, String> {
    let mut config = Config::default();
    for line in text.lines().filter(|entry| !entry.is_empty()) {
        let (key, raw_value) = line
            .split_once('\t')
            .ok_or_else(|| format!("malformed config line: {line}"))?;
        let value = raw_value.to_owned();
        match key {
            "workspace" => config.workspace = value,
            "upstream" => config.upstream = value,
            "coverlet" => config.coverlet = value,
            "test_assembly" => config.test_assembly = value,
            "instrument" => config.instrument.push(value),
            _ => return Err(format!("unknown config key: {key}")),
        }
    }
    for (name, value) in [
        ("workspace", &config.workspace),
        ("upstream", &config.upstream),
        ("coverlet", &config.coverlet),
        ("test_assembly", &config.test_assembly),
    ] {
        if value.is_empty() {
            return Err(format!("config is missing {name}"));
        }
    }
    Ok(config)
}

fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from('"');
    let mut backslashes = 0;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(backslashes));
                out.push(ch);
                backslashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

fn coverlet_args(run: &CoverletRun<'_>) -> Vec<String> {
    let mut args = vec![
        run.test_assembly.to_owned(),
        "--target".to_owned(),
        run.target.to_owned(),
        "--format".to_owned(),
        "lcov".to_owned(),
        "--output".to_owned(),
        run.output.to_owned(),
    ];
    if !run.target_args.is_empty() {
        let joined: Vec<String> = run.target_args.iter().map(|arg| quote_arg(arg)).collect();
        args.push("--targetargs".to_owned());
        args.push(joined.join(" "));
    }
    for dir in run.include_dirs {
        args.push("--include-directory".to_owned());
        args.push(dir.clone());
    }
    for name in run.include_names {
        args.push("--include".to_owned());
        args.push(format!("[{name}]*"));
    }
    if run.include_test_assembly {
        args.push("--include-test-assembly".to_owned());
    }
    args
}

const fn outcome(code: i32) -> Outcome {
    match code {
        0 => Outcome::Passed,
        COVERLET_FAILED => Outcome::CoverletFailed(code),
        _ => Outcome::TestsFailed(code),
    }
}

fn unreadable(path: &Path, error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

fn list_folder(folder: &Path, prefix: &str, found: &mut Runfiles) -> io::Result<()> {
    let at = |error: io::Error| unreadable(folder, &error);
    let mut items = fs::read_dir(folder)
        .map_err(at)?
        .collect::<io::Result<Vec<_>>>()
        .map_err(at)?;
    items.sort_by_key(DirEntry::file_name);
    for item in items {
        let path = item.path();
        let Ok(name) = item.file_name().into_string() else {
            let place = Path::new(prefix).join(item.file_name());
            found.not_utf8.push((place, path));
            continue;
        };
        let rlocation = format!("{prefix}{name}");
        let is_folder = match fs::metadata(&path) {
            Ok(metadata) => metadata.is_dir(),
            Err(_) if path.is_symlink() => false,
            Err(error) => return Err(unreadable(&path, &error)),
        };
        if is_folder {
            list_folder(&path, &format!("{rlocation}/"), found)?;
        } else if rlocation != "MANIFEST" {
            found.entries.push(Entry {
                rlocation,
                target: Some(path.to_string_lossy().into_owned()),
            });
        }
    }
    Ok(())
}

fn runfiles() -> Result<(Runfiles, Option<PathBuf>), String> {
    let dir = env::var_os("RUNFILES_DIR")
        .or_else(|| env::var_os("TEST_SRCDIR"))
        .map(PathBuf::from);
    let manifest = env::var_os("RUNFILES_MANIFEST_FILE")
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .or_else(|| {
            dir.as_ref()
                .map(|base| base.join("MANIFEST"))
                .filter(|path| path.is_file())
        });
    if let Some(found) = manifest {
        let text = fs::read_to_string(&found)
            .map_err(|error| format!("cannot read {}: {error}", found.display()))?;
        let listed = Runfiles {
            entries: plan::parse_manifest(&text),
            not_utf8: Vec::new(),
        };
        return Ok((listed, dir));
    }
    let Some(root) = dir else {
        return Err("no runfiles: set RUNFILES_DIR or RUNFILES_MANIFEST_FILE".to_owned());
    };
    let mut listed = Runfiles::default();
    list_folder(&root, "", &mut listed)
        .map_err(|error| format!("cannot list the runfiles: {error}"))?;
    Ok((listed, Some(root)))
}

fn resolve(entries: &[Entry], rlocation: &str) -> Result<PathBuf, String> {
    entries
        .iter()
        .find(|entry| entry.rlocation == rlocation)
        .and_then(|entry| entry.target.as_ref())
        .map(PathBuf::from)
        .ok_or_else(|| format!("{rlocation} is not in the runfiles"))
}

#[cfg(unix)]
fn link(src: &Path, dst: &Path) -> io::Result<()> {
    use std::os::unix::fs::symlink;
    symlink(src, dst)
}

#[cfg(windows)]
fn link(src: &Path, dst: &Path) -> io::Result<()> {
    let linked = if src.is_dir() {
        dx_os_sys_core::fs::link_dir(src, dst)
    } else {
        std::os::windows::fs::symlink_file(src, dst)
    };
    linked.or_else(|_| dx_tool_sys::tree::copy(src, dst))
}

fn writable_copy(src: &Path, dst: &Path) -> io::Result<()> {
    File::open(src)
        .and_then(|mut from| io::copy(&mut from, &mut File::create(dst)?))
        .map(drop)
        .map_err(|error| {
            let message = format!("copy {} to {}: {error}", src.display(), dst.display());
            io::Error::new(error.kind(), message)
        })
}

fn build_mirror(root: &Path, entries: &[Entry], copies: &BTreeSet<String>) -> io::Result<()> {
    dx_tool_sys::fs::remove_tree(root)?;
    fs::create_dir_all(root)?;
    let plan = plan::plan(entries, copies);
    let place = |rlocation: &str| -> io::Result<PathBuf> {
        let dst = root.join(rlocation);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        Ok(dst)
    };
    for entry in &plan.copy {
        let src = PathBuf::from(entry.target.as_deref().unwrap_or_default());
        writable_copy(&src, &place(&entry.rlocation)?)?;
    }
    for entry in &plan.link {
        let src = PathBuf::from(entry.target.as_deref().unwrap_or_default());
        link(&src, &place(&entry.rlocation)?)?;
    }
    for rlocation in &plan.empty {
        fs::write(place(rlocation)?, b"")?;
    }
    let root_str = manifest_root(&root.to_string_lossy(), Os::host());
    let manifest = plan::render_manifest(entries, &root_str);
    fs::write(root.join("MANIFEST"), &manifest)?;
    fs::write(manifest_beside(root), &manifest)
}

fn link_not_utf8(root: &Path, not_utf8: Vec<(PathBuf, PathBuf)>) -> io::Result<()> {
    for (place, src) in not_utf8 {
        let dst = root.join(place);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        link(&src, &dst)?;
        writeln!(
            io::stderr().lock(),
            "dx: {} is not a UTF-8 name, so the runfiles manifest for this coverage run omits it",
            src.display()
        )
        .unwrap_or_default();
    }
    Ok(())
}

fn manifest_root(root: &str, os: Os) -> String {
    if os == Os::Windows {
        root.replace('\\', "/")
    } else {
        root.to_owned()
    }
}

fn manifest_beside(root: &Path) -> PathBuf {
    let mut path = root.as_os_str().to_owned();
    path.push("_manifest");
    PathBuf::from(path)
}

fn owner_only_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn run_coverlet(root: &Path, tmp: &Path, config: &Config, args: &[String]) -> Result<i32, String> {
    let coverlet = root.join(&config.coverlet).to_string_lossy().into_owned();
    let manifest = manifest_beside(root);
    let test_tmp = env::var_os("TEST_TMPDIR").unwrap_or_else(|| tmp.as_os_str().to_owned());
    let home = tmp.join("home");
    owner_only_dir(&home).map_err(|error| format!("cannot create {}: {error}", home.display()))?;
    let envs = [
        ("RUNFILES_DIR", root.as_os_str()),
        ("TEST_SRCDIR", root.as_os_str()),
        ("JAVA_RUNFILES", root.as_os_str()),
        ("RUNFILES_MANIFEST_FILE", manifest.as_os_str()),
        ("TMPDIR", test_tmp.as_os_str()),
        ("TMP", test_tmp.as_os_str()),
        ("TEMP", test_tmp.as_os_str()),
        ("HOME", home.as_os_str()),
    ];
    let mut command = Command::new(&coverlet);
    let _configured: &mut Command = command
        .args(args)
        .current_dir(root.join(&config.workspace))
        .envs(envs);
    run_command_streamed(&command)
        .map_err(|error| format!("cannot run coverlet {coverlet}: {error}"))?
        .code()
        .ok_or_else(|| "coverlet was killed by a signal".to_owned())
}

fn run() -> Result<i32, String> {
    let target_args: Vec<String> = env::args().skip(1).collect();
    let (Runfiles { entries, not_utf8 }, runfiles_dir) = runfiles()?;
    let config_rlocation = env::var("DX_COVERLET_CONFIG")
        .map_err(|error| format!("DX_COVERLET_CONFIG is not set: {error}"))?;
    let config_path = resolve(&entries, &config_rlocation)?;
    let config_text = fs::read_to_string(&config_path)
        .map_err(|error| format!("cannot read {}: {error}", config_path.display()))?;
    let config = parse_config(&config_text)?;

    let coverage_env = env::var_os("COVERAGE_DIR").map(PathBuf::from);
    let Some(coverage_dir) = coverage_env.filter(|_| !config.instrument.is_empty()) else {
        let upstream = resolve(&entries, &config.upstream)?;
        let exit = run_command_streamed(Command::new(&upstream).args(&target_args))
            .map_err(|error| format!("cannot run {}: {error}", upstream.display()))?;
        return Ok(exit.code().unwrap_or(1));
    };

    let tmp = env::var_os("TEST_TMPDIR")
        .map_or_else(env::temp_dir, PathBuf::from)
        .join("dx_coverlet");
    let root = tmp.join("runfiles");
    let mut assemblies = config.instrument.clone();
    assemblies.push(config.test_assembly.clone());
    let copies = plan::copy_set(&entries, &assemblies);
    build_mirror(&root, &entries, &copies)
        .and_then(|()| link_not_utf8(&root, not_utf8))
        .map_err(|error| format!("cannot mirror runfiles into {}: {error}", root.display()))?;

    let in_mirror = |rlocation: &str| root.join(rlocation).to_string_lossy().into_owned();
    let mut include_dirs = BTreeSet::new();
    let mut include_names = BTreeSet::new();
    for assembly in &config.instrument {
        include_dirs.extend([in_mirror(plan::parent(assembly))]);
        include_names.extend([plan::assembly_name(assembly).to_owned()]);
    }
    let dir_list: Vec<String> = include_dirs.into_iter().collect();
    let name_list: Vec<String> = include_names.into_iter().collect();
    let output = tmp.join("coverage.info");
    let output_str = output.to_string_lossy().into_owned();
    let test_assembly = in_mirror(&config.test_assembly);
    let target = in_mirror(&config.upstream);
    let mut args = coverlet_args(&CoverletRun {
        test_assembly: &test_assembly,
        target: &target,
        include_dirs: &dir_list,
        include_names: &name_list,
        include_test_assembly: config.instrument.contains(&config.test_assembly),
        output: &output_str,
        target_args: &target_args,
    });

    if env::var_os("VERBOSE_COVERAGE").is_some() {
        args.extend(["--verbosity".to_owned(), "detailed".to_owned()]);
    }
    let raw_code = run_coverlet(&root, &tmp, &config, &args)?;
    let code = match outcome(raw_code) {
        Outcome::CoverletFailed(failed) => {
            writeln!(io::stderr().lock(), "dx: coverlet failed").unwrap_or_default();
            return Ok(failed);
        }
        Outcome::TestsFailed(failed) => failed,
        Outcome::Passed => 0i32,
    };

    let report = fs::read_to_string(&output).unwrap_or_default();
    let mut prefixes = vec![in_mirror(&config.workspace)];
    if let Some(dir) = runfiles_dir {
        prefixes.push(dir.join(&config.workspace).to_string_lossy().into_owned());
    }
    let (normalized, kept) = lcov::normalize(&report, &prefixes);
    fs::create_dir_all(&coverage_dir)
        .map_err(|error| format!("cannot create {}: {error}", coverage_dir.display()))?;
    let dat = coverage_dir.join("coverlet.dat");
    fs::write(&dat, normalized)
        .map_err(|error| format!("cannot write {}: {error}", dat.display()))?;
    if code == 0i32 && kept == 0 {
        return Err(format!(
            "coverlet wrote no SF: records for {}",
            config.instrument.join(", ")
        ));
    }
    Ok(code)
}

#[inline]
#[must_use]
pub fn main() -> ExitCode {
    let code = run().unwrap_or_else(|message| {
        writeln!(io::stderr().lock(), "dx: {message}").unwrap_or_default();
        1i32
    });
    process::exit(code);
}
