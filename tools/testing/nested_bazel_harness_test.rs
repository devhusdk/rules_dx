use core::time::Duration;

use dx_nested_core as nested;
use dx_path::host::host_filename;
use dx_testing::http::FakeCache;
use dx_testing::{copy_executable, env_file, read_runfiles, resolve_runfiles, rlocation, run};
use serde_json::Value;
use std::env;
use std::fs;
use std::path;
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_repo_env_refetches_the_probe() {
        let case = nested::case("refetch");
        case.write(
        "probe.bzl",
        r#"def _impl(rctx):
    value = rctx.os.environ.get("DX_REFETCH_PROBE")
    rctx.file("BUILD.bazel", "filegroup(name = \"all\", srcs = [], tags = [\"" + str(value) + "\"])\n")

probe = repository_rule(implementation = _impl, environ = ["DX_REFETCH_PROBE"])
"#,
    );
        case.write("BUILD.bazel", "");
        case.write(
        "MODULE.bazel",
        "module(name = \"refetch\")\n\nprobe = use_repo_rule(\"//:probe.bzl\", \"probe\")\nprobe(name = \"probe\")\n",
    );
        let query = |value: &str| {
            vec![
                "query".to_owned(),
                "--color=no".to_owned(),
                "--curses=no".to_owned(),
                format!("--repo_env=DX_REFETCH_PROBE={value}"),
                "@probe//:all".to_owned(),
            ]
        };
        let first = query("a");
        let first: Vec<&str> = first.iter().map(String::as_str).collect();
        let run = case.bazel(&first);
        assert!(run.status.success(), "{}", run.combined());
        case.shutdown_server();
        let unchanged = case.refetched(&first, "probe-2.log");
        assert!(
            unchanged.is_empty(),
            "an unchanged repo env refetched repositories after a restart: {unchanged:?}"
        );
        let second = query("b");
        let second: Vec<&str> = second.iter().map(String::as_str).collect();
        let changed = case.refetched(&second, "probe-3.log");
        assert!(
            changed.iter().any(|context| context.contains("probe")),
            "a changed repo env did not refetch the probe: {changed:?}"
        );
    }

    #[test]
    fn nested_bazel_runs_the_pinned_binary_in_a_hermetic_environment() {
        let key = env::var(nested::PINNED_ENV)
            .unwrap_or_else(|_| panic!("{} must name the pinned binary", nested::PINNED_ENV));
        let pinned =
            path::absolute(rlocation(&key).expect("pinned runfile")).expect("absolute pinned path");
        let config = nested::Config::from_env().unwrap_or_else(|error| panic!("config: {error}"));
        assert_eq!(config.bazel, pinned);
        assert!(config.bazel.is_absolute(), "{}", config.bazel.display());
        let case = nested::case("pinned");
        fs::write(case.join("MODULE.bazel"), "module(name = \"pinned\")\n")
            .unwrap_or_else(|error| panic!("write MODULE.bazel: {error}"));
        let run = case.bazel(&["version"]);
        assert!(run.status.success(), "{}", run.combined());
        let own = dx_testing::run(&pinned, &["--version"], &[])
            .unwrap_or_else(|error| panic!("pinned --version: {error}"));
        assert!(own.status.success(), "{}", own.stderr);
        let tag = own
            .stdout
            .split_whitespace()
            .last()
            .expect("pinned version token");
        let pinned_file = read_runfiles(".bazelversion");
        let pin = pinned_file.trim();
        assert_eq!(
            tag,
            pin.rsplit_once('/').map_or(pin, |(_, last)| last),
            "the pinned binary is not the .bazelversion build"
        );
        let expected = format!("Build label: {tag}");
        assert!(
            run.stdout.lines().any(|line| line.trim() == expected),
            "{}",
            run.combined()
        );
        #[cfg(target_os = "linux")]
        assert_nested_environment(&case);
    }

    #[test]
    fn nested_bazel_links_files_exactly_when_the_outer_one_does() {
        let config = nested::Config::from_env().unwrap_or_else(|error| panic!("config: {error}"));
        let case = nested::case("symlinks");
        case.write("MODULE.bazel", "module(name = \"symlinks\")\n");
        case.write(
            "link.bzl",
            r#"def _impl(ctx):
    target = ctx.actions.declare_file("target")
    link = ctx.actions.declare_file("link")
    ctx.actions.write(target, "text")
    ctx.actions.symlink(output = link, target_file = target)
    return DefaultInfo(files = depset([link]))

link = rule(implementation = _impl)
"#,
        );
        case.write(
            "BUILD.bazel",
            "load(\":link.bzl\", \"link\")\n\nlink(name = \"links\")\n",
        );
        let build = case.bazel(&["build", "//:links"]);
        assert!(build.status.success(), "{}", build.combined());
        let info = case.bazel(&["info", "bazel-bin"]);
        assert!(info.status.success(), "{}", info.combined());
        let link = PathBuf::from(info.stdout.trim()).join("link");
        assert_eq!(fs::read_to_string(&link).expect("link reads"), "text");
        assert_eq!(
            fs::symlink_metadata(&link).expect("link").is_symlink(),
            config.windows_symlinks != Some(nested::WindowsSymlinks::Off),
            "{}",
            link.display()
        );
    }

    #[test]
    fn outputs_stay_current_in_every_windows_symlink_mode_the_outer_bazel_allows() {
        let config = nested::Config::from_env().unwrap_or_else(|error| panic!("config: {error}"));
        let modes: &[nested::WindowsSymlinks] = match config.windows_symlinks {
            Some(nested::WindowsSymlinks::Off) => &[nested::WindowsSymlinks::Off],
            _ => &[
                nested::WindowsSymlinks::On,
                nested::WindowsSymlinks::Off,
                nested::WindowsSymlinks::On,
            ],
        };
        let case = nested::case("switch");
        case.write("MODULE.bazel", "module(name = \"switch\")\n");
        case.write(
            "copy.bzl",
            r##"_BATCH = "@type \"%~f1\" > \"%~f2\"\r\n"
_SHELL = "#!/bin/sh\nread -r line < \"$1\"\nprintf '%s\\n' \"$line\" > \"$2\"\n"

def _reader_impl(ctx):
    script = ctx.actions.declare_file(ctx.label.name + (".bat" if ctx.attr.windows else ".sh"))
    ctx.actions.write(script, _BATCH if ctx.attr.windows else _SHELL, is_executable = True)
    return DefaultInfo(executable = script, runfiles = ctx.runfiles([ctx.file.data]))

reader = rule(
    implementation = _reader_impl,
    attrs = {
        "data": attr.label(allow_single_file = True),
        "windows": attr.bool(),
    },
    executable = True,
)

def _copies_impl(ctx):
    link = ctx.actions.declare_file("link")
    ctx.actions.symlink(output = link, target_file = ctx.file.data)
    read = ctx.actions.declare_file("read")
    reader = ctx.executable.reader
    ctx.actions.run(
        executable = reader,
        arguments = [reader.path + ".runfiles/_main/" + ctx.file.data.short_path, read.path],
        outputs = [read],
    )
    return DefaultInfo(files = depset([link, read]))

copies = rule(
    implementation = _copies_impl,
    attrs = {
        "data": attr.label(allow_single_file = True),
        "reader": attr.label(cfg = "exec", executable = True),
    },
)
"##,
        );
        case.write(
            "BUILD.bazel",
            &format!(
                r#"load(":copy.bzl", "copies", "reader")

reader(
    name = "reader",
    data = "data.txt",
    windows = {},
)

copies(
    name = "copies",
    data = "data.txt",
    reader = ":reader",
)
"#,
                if cfg!(windows) { "True" } else { "False" }
            ),
        );
        let info = case.bazel(&["info", "bazel-bin"]);
        assert!(info.status.success(), "{}", info.combined());
        let bin = PathBuf::from(info.stdout.trim());
        for (step, mode) in modes.iter().enumerate() {
            for change in ["first", "second"] {
                let text = format!("{change} text of step {step}");
                case.write("data.txt", &format!("{text}\n"));
                let build = case.bazel(&[
                    mode.startup_option(),
                    "build",
                    "--enable_runfiles",
                    "--nobuild_runfile_links",
                    "--disk_cache=",
                    "//:copies",
                ]);
                assert!(build.status.success(), "{}", build.combined());
                let link = bin.join("link");
                assert_eq!(
                    fs::symlink_metadata(&link).expect("link").is_symlink(),
                    !cfg!(windows) || *mode == nested::WindowsSymlinks::On,
                    "{} with {mode:?}",
                    link.display()
                );
                for output in ["link", "read"] {
                    let actual = fs::read_to_string(bin.join(output))
                        .unwrap_or_else(|error| panic!("read {output}: {error}"));
                    assert_eq!(actual.trim(), text, "{output} with {mode:?}");
                }
            }
        }
    }

    #[test]
    fn a_program_that_finds_bazel_on_path_uses_the_server_of_the_test() {
        let case = nested::case("path");
        case.write("MODULE.bazel", "module(name = \"path\")\n");
        let own = case.bazel(&["info", "server_pid"]);
        assert!(own.status.success(), "{}", own.combined());
        let real = fs::canonicalize(case.root()).expect("real workspace path");
        let mut command = case.command(&case.wrapper(), &[]);
        let _configured = command.current_dir(real).args(["info", "server_pid"]);
        let found = case.capture(command, "bazel");
        assert!(found.status.success(), "{}", found.combined());
        assert_eq!(found.stdout.trim(), own.stdout.trim());
    }

    #[cfg(windows)]
    #[test]
    fn a_cmd_genrule_builds_with_the_pinned_bash() {
        let case = nested::case("genrule_shell");
        case.shutdown_server();
        case.write("MODULE.bazel", "module(name = \"genrule_shell\")\n");
        case.write(
            "BUILD.bazel",
            r#"genrule(
    name = "shell",
    outs = ["shell.txt"],
    cmd = "echo built > $@",
)
"#,
        );
        let mut command = case.bazel_command(&["build", "//:shell"]);
        let _shell = command.env("BAZEL_SH", dx_testing::env_rlocation("DX_MSYS2_BASH"));
        let build = case.capture(command, "nested bazel");
        assert!(build.status.success(), "{}", build.combined());
        let info = case.bazel(&["info", "bazel-bin"]);
        assert!(info.status.success(), "{}", info.combined());
        let output = PathBuf::from(info.stdout.trim()).join("shell.txt");
        assert_eq!(
            fs::read_to_string(&output).expect("genrule output"),
            "built\n"
        );
    }

    #[cfg(target_os = "linux")]
    fn assert_nested_environment(case: &nested::Case) {
        let tmpdir = PathBuf::from(env::var_os("TEST_TMPDIR").expect("TEST_TMPDIR"));
        let run = case.bazel(&["info", "output_base"]);
        assert!(run.status.success(), "{}", run.combined());
        let output_base = PathBuf::from(run.stdout.trim());
        assert!(
            output_base.starts_with(case.user_root()),
            "{}",
            output_base.display()
        );
        assert!(
            case.root().starts_with(&tmpdir),
            "{}",
            case.root().display()
        );
        let environ = fs::read(format!("/proc/{}/environ", case.servers()[0])).expect("environ");
        let environ = String::from_utf8_lossy(&environ);
        let vars: Vec<&str> = environ.split('\0').collect();
        let bin = case.wrapper();
        let path = format!("PATH={}:/dx_no_path", bin.parent().expect("bin").display());
        assert!(vars.contains(&path.as_str()), "{vars:?}");
        let home = vars
            .iter()
            .find_map(|var| var.strip_prefix("HOME="))
            .expect("HOME");
        assert!(Path::new(home).starts_with(&tmpdir), "{home}");
    }

    fn tmpdir() -> PathBuf {
        PathBuf::from(env::var_os("TEST_TMPDIR").expect("TEST_TMPDIR"))
    }

    fn probe(shared: &str) -> dx_testing::Run {
        let rel = env::var("DX_NESTED_PROBE")
            .unwrap_or_else(|_| panic!("DX_NESTED_PROBE must name the probe"));
        let version = read_runfiles(".bazelversion");
        let probe_tmp = dx_test_scratch::tempdir("probe").keep();
        let env = [
            ("TEST_TMPDIR", probe_tmp.to_string_lossy().into_owned()),
            (nested::SHARED_ENV, shared.to_owned()),
            (nested::SHARED_LIMIT_ENV, String::new()),
            ("DX_PROBE_BAZEL_VERSION", version.trim().to_owned()),
        ];
        let env: Vec<(&str, &str)> = env
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        let probe = run(&resolve_runfiles(&rel), &[], &env)
            .unwrap_or_else(|error| panic!("run probe: {error}"));
        assert!(probe.status.success(), "{}", probe.combined());
        probe
    }

    fn probe_line<'a>(probe: &'a dx_testing::Run, key: &str) -> &'a str {
        probe
            .stdout
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .unwrap_or_else(|| panic!("probe printed no {key}: {}", probe.combined()))
    }

    fn config(overrides: &[(&str, &Path)]) -> nested::Config {
        nested::Config::from_parts(
            &|name| {
                overrides
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map_or_else(|| env::var_os(name), |(_, value)| Some((*value).into()))
            },
            &nested::resolve_runfile,
        )
        .unwrap_or_else(|error| panic!("config: {error}"))
    }

    fn cached_repos(shared: &Path) -> Vec<PathBuf> {
        fs::read_dir(shared.join("repo-contents/dx1"))
            .expect("repo contents")
            .flatten()
            .flat_map(|inputs| fs::read_dir(inputs.path()).into_iter().flatten().flatten())
            .map(|file| file.path())
            .filter(|file| file.extension().is_some_and(|ext| ext == "recorded_inputs"))
            .collect()
    }

    fn collect_day_old_repos(shared: &Path) {
        let yesterday = SystemTime::now()
            .checked_sub(Duration::from_hours(24))
            .expect("yesterday");
        let stamp = shared.join(".collected");
        fs::write(&stamp, "").expect("stamp");
        for file in cached_repos(shared).into_iter().chain([stamp]) {
            dx_test_scratch::set_modified(&file, yesterday).expect("mtime");
        }
        let scratch = dx_test_scratch::tempdir("full");
        let full = config(&[
            (nested::TMPDIR_ENV, scratch.path()),
            (nested::SHARED_ENV, shared),
            (nested::SHARED_LIMIT_ENV, Path::new("0")),
        ]);
        drop(nested::Server::acquire(full).expect("server"));
    }

    #[test]
    fn a_shared_root_extracts_the_install_base_once_and_reuses_a_repository_until_collected() {
        let root = tmpdir().join("shared");
        let shared = root.to_string_lossy();
        for (collected, extracted, reused) in [
            (false, "true", false),
            (false, "false", true),
            (true, "false", false),
        ] {
            if collected {
                collect_day_old_repos(&root);
            }
            let probe = probe(&shared);
            let log = probe.combined();
            assert_eq!(probe_line(&probe, "extracted"), extracted, "{log}");
            let fetched = probe_line(&probe, "fetched");
            assert_eq!(fetched.is_empty(), reused, "{log}");
            assert_eq!(fetched.contains("dx_probe"), !reused, "{log}");
        }
    }

    #[test]
    fn a_repository_that_a_query_linked_stays_until_its_server_ends() {
        let shared = tmpdir().join("linked");
        nested::release();
        nested::configure(config(&[(nested::SHARED_ENV, &shared)]));
        let case = nested::case("linked");
        case.write("BUILD.bazel", "");
        case.write(
            "MODULE.bazel",
            "module(name = \"linked\")\n\nlinked = use_repo_rule(\"//:linked.bzl\", \"linked\")\nlinked(name = \"linked_repo\")\n",
        );
        case.write(
            "linked.bzl",
            r#"def _impl(rctx):
    rctx.file("BUILD.bazel", "filegroup(name = \"all\")\n")
    return rctx.repo_metadata(reproducible = True)

linked = repository_rule(implementation = _impl)
"#,
        );
        let query = case.bazel(&["query", "@linked_repo//:all"]);
        assert!(query.status.success(), "{}", query.combined());
        let cached = cached_repos(&shared);
        assert!(!cached.is_empty(), "{}", query.combined());
        collect_day_old_repos(&shared);
        assert!(cached.iter().all(|repo| repo.exists()), "{cached:?}");
        drop(case);
        nested::release();
        collect_day_old_repos(&shared);
        assert_eq!(cached_repos(&shared), Vec::<PathBuf>::new());
    }

    #[test]
    fn without_a_shared_root_a_test_extracts_fetches_and_stops_its_server() {
        let probe = probe("");
        assert_eq!(
            probe_line(&probe, "extracted"),
            "true",
            "{}",
            probe.combined()
        );
        assert!(
            probe_line(&probe, "fetched").contains("dx_probe"),
            "{}",
            probe.combined()
        );
        let pid: u32 = probe_line(&probe, "server_pid")
            .trim()
            .parse()
            .unwrap_or_else(|_| panic!("probe printed no server pid: {}", probe.combined()));
        if let Err(error) = dx_test_wait::pid_gone(pid, Duration::ZERO) {
            panic!("nested Bazel server {pid} outlived its test binary: {error}");
        }
    }

    const REMOTE_KEY: &str = "nested-harness-k3y";

    fn write_remote_root(cache: &FakeCache) -> (PathBuf, PathBuf) {
        let root = dx_test_scratch::tempdir("remote").keep();
        let shared = root.join("shared");
        fs::create_dir_all(&shared).expect("shared root");
        let probe = root.join(host_filename("helper"));
        copy_executable(&env_file("DX_NESTED_REMOTE_PROBE"), &probe);
        fs::write(root.join("header"), format!("x-test-key={REMOTE_KEY}\n")).expect("header");
        let helper = probe.display().to_string().replace('\\', "/");
        fs::write(
            shared.join(nested::REMOTE_RC),
            format!(
                "common --remote_cache={}\ncommon --credential_helper=127.0.0.1={helper}\n",
                cache.url()
            ),
        )
        .expect("remote rc");
        (shared, probe)
    }

    fn write_remote_workspace(case: &nested::Case, probe: &Path) {
        case.write("MODULE.bazel", "module(name = \"remote\")\n");
        case.write(
            "probe.bzl",
            r#"def _impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.run(
        outputs = [out],
        executable = ctx.executable.tool,
        arguments = ["write", out.path],
    )
    return DefaultInfo(files = depset([out]))

probe = rule(
    implementation = _impl,
    attrs = {"tool": attr.label(allow_single_file = True, cfg = "exec", executable = True)},
)
"#,
        );
        let tool = host_filename("probe_tool");
        copy_executable(probe, &case.join(&tool));
        case.write(
            "BUILD.bazel",
            &format!(
                "load(\":probe.bzl\", \"probe\")\n\nprobe(name = \"written\", tool = \"{tool}\")\n"
            ),
        );
    }

    fn remote_hits(events: &str) -> u64 {
        events
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter_map(|event| {
                event
                    .pointer("/buildMetrics/actionSummary/runnerCount")?
                    .as_array()
                    .cloned()
            })
            .flatten()
            .filter(|runner| runner["name"] == "remote cache hit")
            .filter_map(|runner| runner["count"].as_u64())
            .sum()
    }

    #[test]
    fn a_nested_build_reads_the_remote_cache_and_neither_writes_it_nor_shows_the_key() {
        let cache = FakeCache::start().expect("start the cache");
        let (shared, probe) = write_remote_root(&cache);
        nested::release();
        nested::configure(config(&[(nested::SHARED_ENV, &shared)]));
        let case = nested::case("remote");
        assert!(case.reads_remote_cache());
        write_remote_workspace(&case, &probe);
        let events = case.join("events.json");
        let flag = format!("--build_event_json_file={}", events.display());
        let build = |extra: &[&str]| {
            let clean = case.bazel(&["clean"]);
            assert!(clean.status.success(), "{}", clean.combined());
            let args = [&["build", "//:written", "--disk_cache=", &flag], extra].concat();
            let run = case.bazel(&args);
            assert!(run.status.success(), "{}", run.combined());
            let text = dx_testing::read(&events);
            for shown in [&run.combined(), &text] {
                assert!(!shown.contains(REMOTE_KEY), "the key shows in {shown}");
            }
            let requests = cache.take_requests();
            assert!(!requests.is_empty(), "{}", run.combined());
            for request in &requests {
                assert_eq!(
                    request.header("x-test-key"),
                    Some(REMOTE_KEY),
                    "{} {}",
                    request.method,
                    request.target
                );
            }
            let puts = requests
                .iter()
                .filter(|request| request.method == "PUT")
                .count();
            (remote_hits(&text), puts)
        };
        assert_eq!(build(&[]), (0, 0), "an empty cache stays empty");
        let (hits, puts) = build(&["--remote_upload_local_results"]);
        assert_eq!(hits, 0);
        assert!(puts > 0, "the seeding build uploads");
        assert_eq!(build(&[]), (1, 0), "the rebuild reads and does not write");
        #[cfg(target_os = "linux")]
        {
            let environ =
                fs::read(format!("/proc/{}/environ", case.servers()[0])).expect("environ");
            assert!(!String::from_utf8_lossy(&environ).contains(REMOTE_KEY));
        }
        drop(case);
        nested::release();
    }
}
