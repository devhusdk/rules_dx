extern crate alloc;

use alloc::collections::BTreeSet;
use core::fmt::Write as _;

pub const PRESET_BAZEL_VERSION: &str = env!("DX_PRESET_BAZEL_VERSION");

pub const PRESET_BAZEL_PIN: &str = env!("DX_PRESET_BAZEL_PIN");

pub const PRESET_FILE: &str = ".dx/bazelrc";

const HEADER_MARKER: &str = "# Vendored Bazel execution preset -- GENERATED";

const UPSTREAM_FLAGS: [Flag; 3] = [
    (
        "build --verbose_failures",
        "Print the full command line of a failed action.",
    ),
    (
        "test --test_output=errors",
        "Show the log of a failing test in the console.",
    ),
    (
        "test --test_verbose_timeout_warnings",
        "Warn when a test runs far under or over its declared size.",
    ),
];

const TOOLCHAIN_FLAGS: [Flag; 4] = [
    (
        "common --@rules_dx//config:toolchains=true",
        "Resolve the toolchains rules_dx registers for shared toolchain types.",
    ),
    (
        "build --features=external_include_paths",
        "Include headers from external repositories as system headers.",
    ),
    (
        "build --host_features=external_include_paths",
        "Do the same for tools built in the exec configuration.",
    ),
    (
        "common --repo_env=RULES_ZIG_CACHE_PREFIX=bazel-out/zig-cache",
        "Keep the Zig cache in the execution root, not in a host directory that every build shares.",
    ),
];

const MODULE_FLAGS: [Flag; 2] = [
    (
        "common --http_max_parallel_downloads=32",
        "Download 32 files at once, not 8; resolving modules without a repository cache fetches hundreds of small registry files.",
    ),
    (
        "common --check_direct_dependencies=error",
        "Fail when MODULE.bazel asks for an older version of a dependency than the build resolves.",
    ),
];

const STRICTNESS_FLAGS: [Flag; 4] = [
    (
        "common --incompatible_disable_starlark_host_transitions",
        "Reject cfg = \"host\" in rule attributes; rules use cfg = \"exec\".",
    ),
    (
        "common --incompatible_config_setting_private_default_visibility",
        "Give a config_setting without a visibility attribute the package's default visibility, not public.",
    ),
    (
        "common --incompatible_check_testonly_for_output_files",
        "Apply testonly to output files through the rule that generates them, as visibility already does.",
    ),
    (
        "common --incompatible_check_external_repo_source_dir_package_boundary",
        "Fail when a source directory in an external repository crosses into a sub-package, as in the main repository.",
    ),
];

const COVERAGE_FLAGS: [Flag; 6] = [
    (
        "common --enable_platform_specific_config",
        "Apply the linux, macos and windows config lines on matching hosts.",
    ),
    (
        "coverage --test_env=GENERATE_LLVM_LCOV=1",
        "Make LLVM coverage write lcov data.",
    ),
    (
        "coverage --combined_report=lcov",
        "Merge the coverage of every test into one lcov report.",
    ),
    (
        "coverage --test_tag_filters=-no-coverage",
        "Skip tests tagged no-coverage during coverage runs.",
    ),
    (
        "coverage --instrumentation_filter=^//",
        "Instrument only targets in the main repository.",
    ),
    (
        "coverage --instrument_test_targets",
        "Instrument test targets so sources a test compiles itself are counted.",
    ),
];

const ACTION_ENV_FLAGS: [Flag; 6] = [
    (
        "common --action_env=TZ=UTC",
        "Run actions in UTC, so a local time that a tool writes does not depend on the time zone of this host. Java on Windows does not read TZ and keeps the zone of the host.",
    ),
    (
        "common --host_action_env=TZ=UTC",
        "Run host-tool actions in UTC too.",
    ),
    (
        "common --action_env=SOURCE_DATE_EPOCH=315532800",
        "Give tools that stamp their output the start of 1980, the first time a zip file can hold, in place of the current time.",
    ),
    (
        "common --host_action_env=SOURCE_DATE_EPOCH=315532800",
        "Give host-tool actions that time too.",
    ),
    (
        "common --action_env=PYTHONHASHSEED=0",
        "Give Python actions a fixed hash seed, so the order of a set is the same in every build.",
    ),
    (
        "common --host_action_env=PYTHONHASHSEED=0",
        "Give host-tool Python actions that seed too.",
    ),
];

const LINUX_FLAGS: [Flag; 4] = [
    (
        "common:linux --action_env=PATH=/bin:/usr/bin",
        "On Linux, give actions only the system directories, so a program installed in /usr/local/bin cannot change a result.",
    ),
    (
        "common:linux --host_action_env=PATH=/bin:/usr/bin",
        "On Linux, give host-tool actions that PATH too.",
    ),
    (
        "common:linux --host_platform=@rules_dx//tools/platforms:host_platform",
        "On Linux, make the host the rules_dx platform of this host, so host and per-platform builds of a target share one configuration.",
    ),
    (
        "build:linux --sandbox_default_allow_network=false",
        "On Linux, sandboxed actions have no network unless tagged requires-network.",
    ),
];

const BUILD_PROFILES: [Flag; 6] = [
    (
        "build --host_compilation_mode=fastbuild",
        "Build host tools without optimization.",
    ),
    (
        "build:dx_build_debug --compilation_mode=dbg",
        "The dx_build_debug config builds with debug symbols.",
    ),
    (
        "build:dx_build_dev --compilation_mode=fastbuild",
        "The dx_build_dev config builds unoptimized for quick edit and test loops.",
    ),
    (
        "build:dx_build_release --compilation_mode=opt",
        "The dx_build_release config builds optimized target code.",
    ),
    (
        "build:dx_build_release --host_compilation_mode=opt",
        "The dx_build_release config also optimizes host tools.",
    ),
    (
        "build:dx_toolchain --compilation_mode=fastbuild",
        "The dx_toolchain config builds toolchains unoptimized.",
    ),
];

const RUNFILES_FLAGS: [Flag; 1] = [(
    "common --nobuild_runfile_links",
    "Build a runfiles tree only when an action or bazel run reads it, not for every target.",
)];

const WINDOWS_FLAGS: [Flag; 6] = [
    (
        r"common:windows --action_env=PATH=/usr/bin;C:\\Windows;C:\\Windows\\System32;C:\\Windows\\System32\\WindowsPowerShell\\v1.0",
        "On Windows, give actions the same PATH on every host, the shell's own /usr/bin and then the system directories.",
    ),
    (
        r"common:windows --host_action_env=PATH=/usr/bin;C:\\Windows;C:\\Windows\\System32;C:\\Windows\\System32\\WindowsPowerShell\\v1.0",
        "On Windows, give host-tool actions that PATH too.",
    ),
    (
        "build:windows --enable_runfiles",
        "On Windows, give tests a runfiles directory instead of only a manifest.",
    ),
    (
        "common:windows --host_platform=@rules_dx//tools/platforms:windows_msvc_host",
        "On Windows, build host tools on the MSVC-ABI host.",
    ),
    (
        "common:windows --extra_execution_platforms=@rules_dx//tools/platforms:windows_msvc_host,@rules_dx//tools/platforms:host",
        "On Windows, prefer the MSVC-ABI host for actions and keep the plain host as a fallback.",
    ),
    (
        "common:windows --override_platform_cpu_name=@rules_dx//tools/platforms:windows_msvc_host=wx",
        "On Windows, name the MSVC-ABI host output directory wx.",
    ),
];

const MACOS_FLAGS: [Flag; 8] = [
    (
        "common:macos --action_env=PATH=/bin:/usr/bin",
        "On macOS, give actions only the system directories, so a Homebrew program in /usr/local/bin cannot change a result.",
    ),
    (
        "common:macos --host_action_env=PATH=/bin:/usr/bin",
        "On macOS, give host-tool actions that PATH too.",
    ),
    (
        "common:macos --host_platform=@rules_dx//tools/platforms:host_platform",
        "On macOS, make the host the rules_dx platform of this host too.",
    ),
    (
        "common:macos --macos_minimum_os=14.0",
        "On macOS, target macOS 14.0.",
    ),
    (
        "common:macos --host_macos_minimum_os=14.0",
        "On macOS, build host tools for macOS 14.0 too.",
    ),
    (
        "common:macos --action_env=MACOSX_DEPLOYMENT_TARGET=14.0",
        "On macOS, give Cargo build scripts the same macOS 14.0 deployment target.",
    ),
    (
        "common:macos --host_action_env=MACOSX_DEPLOYMENT_TARGET=14.0",
        "On macOS, give host-tool Cargo build scripts the same macOS 14.0 deployment target.",
    ),
    (
        "build:macos --sandbox_default_allow_network=false",
        "On macOS, sandboxed actions have no network unless tagged requires-network.",
    ),
];

const JVM_FLAGS: [Flag; 4] = [
    (
        "build --java_runtime_version=remotejdk_25",
        "Run Java targets on the downloaded JDK 25, not a host JDK.",
    ),
    (
        "build --tool_java_runtime_version=remotejdk_25",
        "Run Java build tools on the downloaded JDK 25.",
    ),
    (
        "build --java_language_version=17",
        "Compile Java at language level 17, which also selects the Java 17 platform classes.",
    ),
    (
        "build --tool_java_language_version=17",
        "Compile Java build tools at language level 17.",
    ),
];

const WORKER_FLAGS: [Flag; 2] = [
    (
        "build:linux --worker_sandboxing",
        "On Linux, run persistent workers, such as the JVM checks, in a sandbox like other local actions.",
    ),
    (
        "build:macos --worker_sandboxing",
        "On macOS, run persistent workers in a sandbox too.",
    ),
];

const CI_CORRECTNESS_FLAGS: [Flag; 2] = [
    (
        "common:ci --lockfile_mode=error",
        "Under --config=ci, fail when MODULE.bazel.lock is out of date.",
    ),
    (
        "common:ci --repo_env=JAVA_HOME=dx-no-local-jdk",
        "Under --config=ci, skip probing the host JDK for @local_jdk.",
    ),
];

const TELEMETRY_FLAGS: [Flag; 1] = [(
    "common --repo_env=DO_NOT_TRACK=1",
    "Opt out of aspect_tools_telemetry usage reports.",
)];

const RESOURCE_FLAGS: [Flag; 30] = [
    (
        "startup --host_jvm_args=-XX:MaxHeapFreeRatio=30",
        "Let the Bazel server return unused heap to the system sooner.",
    ),
    (
        "startup --host_jvm_args=-XX:MinHeapFreeRatio=10",
        "Keep little spare heap after a garbage collection.",
    ),
    (
        "startup --host_jvm_args=-XX:+UnlockExperimentalVMOptions",
        "Accept the experimental JVM option below for the Bazel server.",
    ),
    (
        "startup --host_jvm_args=-XX:G1ExpandByPercentOfAvailable=5",
        "Grow the Bazel server heap in steps of 5% of the room left below its cap, not 20%.",
    ),
    (
        "startup --host_jvm_args=-XX:TrimNativeHeapInterval=10000",
        "Return freed native memory of the Bazel server to the system every 10 seconds.",
    ),
    (
        "startup --host_jvm_args=-XX:+UseStringDeduplication",
        "Keep one copy of equal strings, such as labels and paths, in the Bazel server heap.",
    ),
    (
        "startup --host_jvm_args=-XX:MaxRAMPercentage=50",
        "Cap the Bazel server heap at half of host memory.",
    ),
    (
        "common --local_resources=memory=HOST_RAM*.25",
        "Schedule local actions within a quarter of host memory.",
    ),
    (
        "common --local_resources=cpu=HOST_CPUS*.75",
        "Leave a quarter of the CPUs for the rest of the machine.",
    ),
    (
        "startup --shutdown_on_low_sys_mem",
        "Stop an idle Bazel server when the host runs low on memory.",
    ),
    (
        "common --disk_cache_gc_max_age=14d",
        "Drop disk cache entries unused for 14 days.",
    ),
    (
        "common --disk_cache_gc_max_size=40G",
        "Keep the disk cache under 40 GB.",
    ),
    (
        "common --experimental_repository_cache_gc_max_size=30G",
        "Keep the repository cache downloads under 30 GB.",
    ),
    (
        "common --experimental_repository_cache_gc_max_age=30d",
        "Drop repository cache downloads unused for 30 days.",
    ),
    (
        "common --experimental_repository_cache_gc_idle_delay=2m",
        "Collect the repository cache downloads once the server has idled for 2 minutes.",
    ),
    (
        "common --repo_contents_cache_gc_max_size=80G",
        "Keep the repository contents cache under 80 GB of file contents, about 85 GiB on disk.",
    ),
    (
        "common --repo_contents_cache_gc_idle_delay=2m",
        "Collect the repository contents cache once the server has idled for 2 minutes.",
    ),
    (
        "common --repo_contents_cache_gc_min_free_space=20G",
        "After each command, collect the least recently used repository contents cache entries until the disk has 20 GB free.",
    ),
    (
        "common --experimental_repo_contents_cache_read_only",
        "Make repos read-only once they enter the repository contents cache, so no build edits a shared copy.",
    ),
    (
        "common --action_cache_gc_max_age=14d",
        "Drop action cache entries unused for 14 days.",
    ),
    (
        "common --install_base_gc_max_age=7d",
        "Delete the install bases of Bazel binaries unused for 7 days.",
    ),
    (
        "build --experimental_shrink_worker_pool",
        "Shrink persistent worker pools when memory runs low.",
    ),
    (
        "build --experimental_total_worker_memory_limit_mb=4096",
        "Cap the memory of all persistent workers together at 4 GB.",
    ),
    (
        "build:linux --experimental_worker_multiplex_sandboxing",
        "On Linux, run sandboxed Javac actions in one multiplex worker JVM instead of one JVM each.",
    ),
    (
        "build:macos --experimental_worker_multiplex_sandboxing",
        "On macOS, run sandboxed Javac actions in one multiplex worker JVM instead of one JVM each.",
    ),
    (
        "build --worker_max_instances=JavacCheck=2",
        "Run at most two javac check workers.",
    ),
    (
        "build --worker_max_instances=KotlincCheck=2",
        "Run at most two kotlinc check workers.",
    ),
    (
        "build --worker_max_instances=ScalacCheck=2",
        "Run at most two scalac check workers.",
    ),
    (
        "build --worker_max_instances=DxQualityPlan=HOST_CPUS*4",
        "Run four quality plan workers per CPU, since a plan request reserves no local resources and four workers in all left CI runners idle with thousands of plans queued.",
    ),
    (
        "build --worker_max_instances=DxQualityParse=HOST_CPUS*4",
        "Run four quality parse workers per CPU, as for plans.",
    ),
];

const SANDBOX_FLAGS: [Flag; 5] = [
    (
        "build:linux --experimental_inmemory_sandbox_stashes",
        "On Linux, keep reusable sandboxes in server memory instead of on disk.",
    ),
    (
        "build:macos --experimental_inmemory_sandbox_stashes",
        "On macOS, keep reusable sandboxes in server memory instead of on disk.",
    ),
    (
        "build:ci --noexperimental_inmemory_sandbox_stashes",
        "Under --config=ci, keep sandboxes on disk.",
    ),
    (
        "build --experimental_worker_sandbox_inmemory_tracking=DxQualityPlan",
        "Track the sandbox contents of quality plan workers in memory instead of reading them from disk.",
    ),
    (
        "build --experimental_worker_sandbox_inmemory_tracking=DxQualityParse",
        "Track the sandbox contents of quality parse workers in memory instead of reading them from disk.",
    ),
];

const OUTPUT_PATH_FLAGS: [Flag; 2] = [
    (
        "common --experimental_output_paths=strip",
        "Drop the configuration from output paths of actions that support it.",
    ),
    (
        "common:rules_xcodeproj --experimental_output_paths=off",
        "Under --config=rules_xcodeproj, keep the configuration in output paths, since that config builds without a sandbox.",
    ),
];

const REMOTE_CACHE_FLAGS: [Flag; 7] = [
    (
        "common --remote_cache_compression",
        "Compress remote cache transfers with zstd.",
    ),
    (
        "common --remote_timeout=60s",
        "Give up on a remote cache call after 60 seconds.",
    ),
    (
        "common --remote_retries=2",
        "Retry a failed remote cache call twice.",
    ),
    (
        "common --grpc_keepalive_time=30s",
        "Ping idle remote cache connections every 30 seconds so dropped ones are found early.",
    ),
    (
        "common --jobs=256",
        "Check up to 256 actions against the remote cache at once. Local actions still wait for a free CPU.",
    ),
    (
        "common --experimental_async_execution",
        "Let actions wait on the remote cache without holding a scheduler thread.",
    ),
    (
        "common --remote_max_connections=256",
        "Open up to 256 remote connections so cache lookups are not queued behind each other.",
    ),
];

const CI_PERFORMANCE_FLAGS: [Flag; 8] = [
    (
        "common:ci --remote_local_fallback",
        "Under --config=ci, build locally when the remote cache fails.",
    ),
    (
        "common:ci --incompatible_remote_local_fallback_for_remote_cache",
        "Under --config=ci, build locally when the remote cache cannot be reached, instead of failing the action.",
    ),
    (
        "common:ci --loading_phase_threads=32",
        "Under --config=ci, look up 32 repositories at once.",
    ),
    (
        "common:ci --remote_download_toplevel",
        "Under --config=ci, download only the outputs the command names, not every cached intermediate.",
    ),
    (
        "common:ci --experimental_collect_pressure_stall_indicators",
        "Under --config=ci, record Linux pressure stall data in the profile.",
    ),
    (
        "common:ci --experimental_collect_resource_estimation",
        "Under --config=ci, record CPU and memory estimates of local actions in the profile.",
    ),
    (
        "test:ci --test_summary=short_uncached",
        "Under --config=ci, list only the tests that ran, not every cached one.",
    ),
    (
        "common:ci-pr --noremote_upload_local_results",
        "Under --config=ci-pr, read the remote cache without writing to it.",
    ),
];

const CI_RESOURCE_FLAGS: [Flag; 3] = [
    (
        "common:ci --local_resources=cpu=HOST_CPUS",
        "Under --config=ci, schedule local actions on every CPU.",
    ),
    (
        "common:ci --disk_cache=",
        "Under --config=ci, keep no local disk cache.",
    ),
    (
        "common:ci --repo_contents_cache_gc_max_age=60d",
        "Under --config=ci, drop repository contents cache entries unused for 60 days.",
    ),
];

const SECTIONS: [(&str, &[&[Flag]]); 3] = [
    (
        "Correctness: flags that change what a build or test produces.",
        &[
            &UPSTREAM_FLAGS,
            &MODULE_FLAGS,
            &STRICTNESS_FLAGS,
            &TOOLCHAIN_FLAGS,
            &COVERAGE_FLAGS,
            &ACTION_ENV_FLAGS,
            &LINUX_FLAGS,
            &RUNFILES_FLAGS,
            &WINDOWS_FLAGS,
            &MACOS_FLAGS,
            &JVM_FLAGS,
            &WORKER_FLAGS,
            &TELEMETRY_FLAGS,
            &CI_CORRECTNESS_FLAGS,
        ],
    ),
    (
        "Performance: build speed and the dx compilation configs.",
        &[
            &BUILD_PROFILES,
            &SANDBOX_FLAGS,
            &OUTPUT_PATH_FLAGS,
            &REMOTE_CACHE_FLAGS,
            &CI_PERFORMANCE_FLAGS,
        ],
    ),
    (
        "Resources: memory, CPU and cache limits for the host.",
        &[&RESOURCE_FLAGS, &CI_RESOURCE_FLAGS],
    ),
];

pub const DEFAULT_REPO: &str = "rules_dx";

const CC_OFF_FLAGS: [&str; 5] = [
    "common:linux --repo_env=DX_CC_TOOLCHAINS=off",
    "common:linux --repo_env=BAZEL_DO_NOT_DETECT_CPP_TOOLCHAIN=1",
    "common:macos --repo_env=DX_CC_TOOLCHAINS=off",
    "common:macos --repo_env=BAZEL_DO_NOT_DETECT_CPP_TOOLCHAIN=1",
    "common:macos --repo_env=BAZEL_NO_APPLE_CPP_TOOLCHAIN=1",
];

const SETTINGS_OFF_FLAG: &str = "common --repo_env=DX_LANG_SETTINGS_OFF=";

const USER_BAZELRC: &str = "user.bazelrc";

const USER_IMPORT: &str = "try-import %workspace%/user.bazelrc";

pub const IMPORT_COMMENT: &str = "# dx Bazel preset; comment out the import to drop it.";

type Flag = (&'static str, &'static str);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportState {
    Absent,
    Active,
    CommentedOut,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PresetError {
    OwnedCollision { lines: String },
}

impl core::fmt::Display for PresetError {
    #[inline]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::OwnedCollision { lines } => write!(
                f,
                "preset.update: root .bazelrc duplicates preset lines; reconcile (remove owned duplicates, keep project overrides explicit): {lines}"
            ),
        }
    }
}

impl core::error::Error for PresetError {}
#[must_use]
#[inline]
pub fn render(repo: &str) -> String {
    let mut out = format!(
        "{HEADER_MARKER}, do not edit.\n\
         # Regenerate: `dx init --apply`.\n"
    );
    for (title, groups) in SECTIONS {
        writeln!(out, "\n# {title}").unwrap_or_default();
        for entry in groups.iter().flat_map(|group| group.iter()) {
            let (flag, comment) = (&entry.0, &entry.1);
            writeln!(
                out,
                "\n# {comment}\n{}",
                flag.replace("@rules_dx//", &format!("@{repo}//"))
            )
            .unwrap_or_default();
        }
    }
    out
}

const PAGE_INTRO: &str = "# Bazel preset\n\n\
`dx init --apply` writes these lines to `.dx/bazelrc`, and each dx command keeps the file up to date. \
Set a flag again in `user.bazelrc` or `~/.bazelrc` to change its value. \
Lines that depend on `dx.toml` are listed in [Init](cli/commands/init.md).\n";

#[must_use]
#[inline]
pub fn page() -> String {
    let mut out = String::from(PAGE_INTRO);
    for (title, groups) in SECTIONS {
        let (name, rest) = title.split_once(": ").unwrap_or((title, ""));
        let mut chars = rest.chars();
        let summary: String = chars
            .next()
            .map(|first| first.to_ascii_uppercase())
            .into_iter()
            .chain(chars)
            .collect();
        writeln!(
            out,
            "\n## {name}\n\n{summary}\n\n| Line | What it does |\n| --- | --- |"
        )
        .unwrap_or_default();
        for entry in groups.iter().flat_map(|group| group.iter()) {
            let (flag, comment) = (&entry.0, &entry.1);
            writeln!(out, "| `{flag}` | {comment} |").unwrap_or_default();
        }
    }
    out
}

#[must_use]
#[inline]
pub fn render_cc_off(repo: &str) -> String {
    let mut out = String::from("\n# No family needs a C or C++ toolchain.\n");
    for flag in CC_OFF_FLAGS {
        out.push_str(&flag.replace("@rules_dx//", &format!("@{repo}//")));
        out.push('\n');
    }
    out
}

#[must_use]
#[inline]
pub fn render_build_settings_off(languages: &[String]) -> String {
    if languages.is_empty() {
        return String::new();
    }
    format!(
        "\n# No family uses the rule sets of these languages.\n{SETTINGS_OFF_FLAG}{}\n",
        languages.join(",")
    )
}

#[must_use]
#[inline]
pub fn import_line() -> String {
    format!("try-import %workspace%/{PRESET_FILE}")
}

#[must_use]
#[inline]
pub fn prepend_import(text: &str, registry: Option<&str>) -> String {
    let (bom, rest) = match text.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", text),
    };
    let eol = if rest.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::from(bom);
    out.push_str(IMPORT_COMMENT);
    out.push_str(eol);
    out.push_str(&import_line());
    out.push_str(eol);
    if let Some(line) = registry {
        out.push_str(eol);
        out.push_str(line);
        out.push_str(eol);
    }
    if !rest.is_empty() {
        out.push_str(eol);
        out.push_str(rest);
    }
    let user_imported = joined_lines(rest).lines().any(|raw| {
        let line = raw.trim();
        let body = line.strip_prefix('#').map_or(line, str::trim);
        workspace_import(body).as_deref() == Some(USER_BAZELRC)
    });
    if !user_imported {
        if !rest.is_empty() && !rest.ends_with('\n') {
            out.push_str(eol);
        }
        out.push_str(eol);
        out.push_str(USER_IMPORT);
        out.push_str(eol);
    }
    out
}

fn joined_lines(text: &str) -> String {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\\\r\n", "")
        .replace("\\\n", "")
}

fn rc_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut chars = line.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            word.extend(chars.next());
            continue;
        }
        match quote {
            Some(open) if ch == open => quote = None,
            None if ch == '#' => break,
            None if matches!(ch, '"' | '\'') => quote = Some(ch),
            None if matches!(ch, ' ' | '\t' | '\r' | '\n') => {
                if !word.is_empty() {
                    words.push(core::mem::take(&mut word));
                }
            }
            _ => word.push(ch),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

fn import_of(line: &str) -> Option<(String, String)> {
    let [command, target] = <[String; 2]>::try_from(rc_words(line)).ok()?;
    if command != "import" && command != "try-import" {
        return None;
    }
    let rel = target
        .strip_prefix("%workspace%/")?
        .trim_start_matches('/')
        .to_owned();
    Some((command, rel))
}

#[must_use]
#[inline]
pub fn workspace_import(line: &str) -> Option<String> {
    import_of(line).map(|(_, rel)| rel)
}

#[must_use]
#[inline]
pub fn import_state(text: &str) -> ImportState {
    let mut state = ImportState::Absent;
    for raw in joined_lines(text).lines() {
        let line = raw.trim();
        let (body, found) = match line.strip_prefix('#') {
            Some(body) => (body.trim(), ImportState::CommentedOut),
            None => (line, ImportState::Active),
        };
        let Some((command, rel)) = import_of(body) else {
            continue;
        };
        if command != "try-import" || rel != PRESET_FILE {
            continue;
        }
        if found == ImportState::Active {
            return found;
        }
        state = found;
    }
    state
}

#[must_use]
#[inline]
pub fn rendered_flag_lines(rendered: &str) -> BTreeSet<String> {
    rendered
        .lines()
        .filter_map(|line| {
            if line.is_empty() || line.starts_with('#') {
                None
            } else {
                Some(line.to_owned())
            }
        })
        .collect()
}

#[must_use]
#[inline]
pub fn collision_lines(rendered: &str) -> BTreeSet<String> {
    let mut lines = rendered_flag_lines(rendered);
    let exempt = [
        &TELEMETRY_FLAGS[..],
        &JVM_FLAGS,
        &REMOTE_CACHE_FLAGS,
        &CI_CORRECTNESS_FLAGS,
        &CI_PERFORMANCE_FLAGS,
        &CI_RESOURCE_FLAGS,
    ];
    for entry in exempt.iter().flat_map(|group| group.iter()) {
        let line = &entry.0;
        let _unused = lines.remove(*line);
    }
    lines
}

#[must_use]
#[inline]
pub fn owned_collisions_in_content(root_content: &str, rendered: &str) -> Vec<String> {
    let owned = collision_lines(rendered);
    let mut collisions = Vec::new();
    for raw in joined_lines(root_content).lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with("import ") || line.starts_with("try-import ") {
            continue;
        }
        if owned.contains(line) {
            collisions.push(line.to_owned());
        }
    }
    collisions.sort();
    collisions.dedup();
    collisions
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXECUTOR_OPTIONS: [&str; 5] = [
        "remote_executor",
        "remote_default_exec_properties",
        "remote_default_platform_property",
        "remote_exec_header",
        "remote_execution_priority",
    ];

    #[test]
    fn the_server_trims_its_native_heap_periodically() {
        assert!(
            rendered_flag_lines(&render("my_dx"))
                .contains("startup --host_jvm_args=-XX:TrimNativeHeapInterval=10000")
        );
    }

    #[test]
    fn consumer_preset_keeps_server_and_toolchains_warm() {
        let rendered = render("my_dx");
        assert!(!rendered.contains("--max_idle_secs"));
    }

    #[test]
    fn the_page_lists_every_preset_line_once() {
        let page = page();
        let rows: Vec<&str> = page
            .lines()
            .filter_map(|line| line.strip_prefix("| `"))
            .filter_map(|row| row.split_once("` |"))
            .map(|(flag, _)| flag)
            .collect();
        assert_eq!(rows, flag_sequence(&render(DEFAULT_REPO)));
    }

    #[test]
    fn sandboxed_javac_shares_one_multiplex_worker() {
        assert!(
            rendered_flag_lines(&render("my_dx"))
                .contains("build:linux --experimental_worker_multiplex_sandboxing")
        );
    }

    #[test]
    fn quality_plan_and_parse_pools_scale_with_the_cpus() {
        let flags = rendered_flag_lines(&render("my_dx"));
        for mnemonic in ["DxQualityPlan", "DxQualityParse"] {
            assert!(
                flags.contains(
                    format!("build --worker_max_instances={mnemonic}=HOST_CPUS*4").as_str()
                )
            );
        }
    }

    #[test]
    fn windows_javac_workers_are_never_multiplex_sandboxed() {
        let flags = rendered_flag_lines(&render("my_dx"));
        assert!(!flags.contains("build --experimental_worker_multiplex_sandboxing"));
        assert!(!flags.contains("build:windows --experimental_worker_multiplex_sandboxing"));
    }

    #[test]
    fn every_host_keeps_the_zig_cache_in_the_execution_root() {
        let rendered = render("my_dx");
        let zig_cache: Vec<&str> = flag_sequence(&rendered)
            .into_iter()
            .filter(|flag| flag.contains("RULES_ZIG_CACHE_PREFIX"))
            .collect();
        assert_eq!(
            zig_cache,
            ["common --repo_env=RULES_ZIG_CACHE_PREFIX=bazel-out/zig-cache"]
        );
    }

    #[test]
    fn every_host_fixes_the_path_of_its_actions_to_system_directories() {
        let flags = rendered_flag_lines(&render("my_dx"));
        for os in ["linux", "macos", "windows"] {
            for name in ["action_env", "host_action_env"] {
                let start = format!("common:{os} --{name}=PATH=");
                let paths: Vec<&str> = flags
                    .iter()
                    .filter_map(|flag| flag.strip_prefix(&start))
                    .collect();
                let [path] = paths[..] else {
                    panic!("{os} sets {name} PATH {} times", paths.len());
                };
                assert!(!path.contains("local"), "{os} {name}: {path}");
            }
        }
    }

    #[test]
    fn output_paths_are_stripped_on_every_host() {
        let flags = rendered_flag_lines(&render("my_dx"));
        let output_paths: Vec<&str> = flags
            .iter()
            .map(String::as_str)
            .filter(|flag| flag.contains("--experimental_output_paths"))
            .collect();
        assert_eq!(
            output_paths,
            [
                "common --experimental_output_paths=strip",
                "common:rules_xcodeproj --experimental_output_paths=off",
            ]
        );
    }

    fn flag_sequence(rendered: &str) -> Vec<&str> {
        rendered
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect()
    }

    fn option_value(option: &str) -> (&str, &str) {
        let trimmed = option.trim_start_matches('-');
        match trimmed.split_once('=') {
            Some((name, value)) => (name, value),
            None => match trimmed.strip_prefix("no") {
                Some(name) => (name, "false"),
                None => (trimmed, "true"),
            },
        }
    }

    #[test]
    fn host_config_lines_are_not_overridden_by_plain_lines() {
        let rendered = render(DEFAULT_REPO);
        let lines: Vec<(&str, &str)> = flag_sequence(&rendered)
            .into_iter()
            .filter_map(|line| line.split_once(' '))
            .collect();
        for entry in &lines {
            let (command, option) = (&entry.0, &entry.1);
            let Some((_, host)) = command.split_once(':') else {
                continue;
            };
            if !["linux", "macos", "windows"].contains(&host) {
                continue;
            }
            let (name, value) = option_value(option);
            let clash = lines.iter().find(|other| {
                let (other_command, other_option) = (&other.0, &other.1);
                let (other_name, other_value) = option_value(other_option);
                let same_setting = if ["features", "host_features"].contains(&name) {
                    other_value.trim_start_matches('-') == value.trim_start_matches('-')
                } else if name.ends_with("_env") {
                    other_value.split_once('=').map(|pair| pair.0)
                        == value.split_once('=').map(|pair| pair.0)
                } else {
                    true
                };
                !other_command.contains(':')
                    && other_name == name
                    && same_setting
                    && other_value != value
            });
            assert_eq!(clash, None, "{command} {option}");
        }
    }

    #[test]
    fn prepend_import_keeps_bom_eol_and_rest() {
        let crlf = prepend_import("\u{feff}build --x\r\n", None);
        assert!(crlf.starts_with("\u{feff}# dx Bazel preset"));
        assert!(crlf.ends_with("\r\n\r\nbuild --x\r\n\r\ntry-import %workspace%/user.bazelrc\r\n"));
        assert!(!crlf.replace("\r\n", "").contains('\n'));
        let lf = prepend_import("build --x\n", None);
        assert!(lf.ends_with("\n\nbuild --x\n\ntry-import %workspace%/user.bazelrc\n"));
        assert_eq!(import_state(&lf), ImportState::Active);
        let kept = prepend_import("try-import %workspace%/user.bazelrc\n", None);
        assert_eq!(imports(&kept), [PRESET_FILE, USER_BAZELRC]);
        assert_eq!(
            prepend_import("", None),
            format!("{IMPORT_COMMENT}\n{}\n\n{USER_IMPORT}\n", import_line())
        );
    }

    #[test]
    fn prepend_import_puts_the_registry_before_the_lines_and_imports_of_the_user() {
        let registry = "common --registry=https://bcr.example";
        for rest in ["", "try-import %workspace%/user.bazelrc\r\nbuild --x\r\n"] {
            let text = prepend_import(rest, Some(registry));
            let lines: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
            assert_eq!(
                lines.get(1..4),
                Some([import_line().as_str(), registry, USER_IMPORT].as_slice()),
                "{rest:?}"
            );
        }
    }

    #[test]
    fn prepend_import_adds_the_user_import_unless_a_line_imports_it() {
        let prose = prepend_import("# Put personal flags in user.bazelrc\n", None);
        assert_eq!(imports(&prose), [PRESET_FILE, USER_BAZELRC]);
        for rest in [
            "try-import %workspace%/user.bazelrc\n",
            "import %workspace%/user.bazelrc # personal flags\n",
            "try-import \\\n  '%workspace%/user.bazelrc'\n",
            "# try-import %workspace%/user.bazelrc\n",
        ] {
            assert!(prepend_import(rest, None).ends_with(rest), "{rest:?}");
        }
    }

    #[test]
    fn labels_follow_the_repo_name() {
        let text = render("my_dx");
        let flags = rendered_flag_lines(&text);
        assert!(
            flags.contains(
                "common:windows --host_platform=@my_dx//tools/platforms:windows_msvc_host"
            )
        );
        assert!(flags.iter().all(|line| !line.contains("@rules_dx//")));
        assert_ne!(text, render(DEFAULT_REPO));
    }

    #[test]
    fn the_setting_repos_test_covers_every_preset_setting() {
        let rendered = render(DEFAULT_REPO);
        let preset: BTreeSet<&str> = rendered
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split_once("--@rules_dx"))
            .filter_map(|(_, setting)| setting.split('=').next())
            .collect();
        let covered = std::env::var("DX_PRESET_SETTINGS").expect("DX_PRESET_SETTINGS");
        assert_eq!(preset, covered.split(' ').collect());
    }

    #[test]
    fn macos_flags_build_for_the_minimum_macos() {
        let table = include_str!("../../../platforms/platforms.json");
        let versions: BTreeSet<&str> = MACOS_FLAGS
            .iter()
            .filter_map(|(line, _)| line.rsplit_once('='))
            .filter(|(name, _)| {
                name.ends_with("macos_minimum_os") || name.ends_with("MACOSX_DEPLOYMENT_TARGET")
            })
            .map(|(_, version)| version)
            .collect();
        assert_eq!(versions.len(), 1, "{versions:?}");
        for version in versions {
            assert!(
                table.contains(&format!("\"macos\": \"{version}\"")),
                "macOS {version} does not match min_os in platforms/platforms.json"
            );
        }
    }

    #[test]
    fn one_file_holds_every_section_in_order() {
        let rendered = render(DEFAULT_REPO);
        let expected: Vec<&str> = SECTIONS
            .iter()
            .flat_map(|entry| {
                let groups = &entry.1;
                groups.iter().flat_map(|group| group.iter())
            })
            .map(|entry| {
                let flag = &entry.0;
                *flag
            })
            .collect();
        assert_eq!(flag_sequence(&rendered), expected);
        let titles: Vec<&str> = rendered
            .lines()
            .filter_map(|line| line.strip_prefix("# "))
            .filter(|line| {
                SECTIONS.iter().any(|entry| {
                    let title = &entry.0;
                    title == line
                })
            })
            .collect();
        assert_eq!(titles, SECTIONS.map(|(title, _)| title));
    }

    #[test]
    fn the_file_starts_with_the_shared_header() {
        let rendered = render(DEFAULT_REPO);
        let mut lines = rendered.lines();
        assert_eq!(
            lines.next(),
            Some("# Vendored Bazel execution preset -- GENERATED, do not edit.")
        );
        assert_eq!(lines.next(), Some("# Regenerate: `dx init --apply`."));
        assert!(rendered.starts_with(HEADER_MARKER));
        assert!(rendered.ends_with('\n'));
        assert!(!rendered.ends_with("\n\n"));
        assert!(!rendered.contains('\r'));
    }

    #[test]
    fn every_flag_line_has_a_comment_directly_above() {
        let rendered = render(DEFAULT_REPO);
        let lines: Vec<&str> = rendered.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let above = index
                .checked_sub(1)
                .and_then(|i| lines.get(i))
                .copied()
                .unwrap_or_default();
            assert!(above.starts_with("# "), "{line} has no comment");
            let below = lines.get(index + 1).copied().unwrap_or_default();
            assert!(!below.starts_with('#'), "{line} comment is below");
        }
        for (_, groups) in SECTIONS {
            for entry in groups.iter().flat_map(|group| group.iter()) {
                let comment = &entry.1;
                assert!(!comment.contains('\n'), "{comment}");
                assert!(!comment.contains(':'), "{comment}");
            }
        }
    }

    #[test]
    fn no_flag_line_repeats() {
        let rendered = render(DEFAULT_REPO);
        let sequence = flag_sequence(&rendered);
        assert_eq!(rendered_flag_lines(&rendered).len(), sequence.len());
    }

    #[test]
    fn the_preset_enables_no_remote_circuit_breaker() {
        let rendered = render(DEFAULT_REPO);
        assert!(
            !rendered.contains("circuit_breaker"),
            "the preset sets a circuit breaker flag:\n{rendered}"
        );
    }

    fn is_strategy_option(name: &str) -> bool {
        name == "strategy" || name == "strategy_regexp" || name.ends_with("_strategy")
    }

    fn executor_settings(rc: &str) -> Vec<String> {
        let mut found = Vec::new();
        for line in joined_lines(rc).lines() {
            let words = rc_words(line);
            let Some((command, options)) = words.split_first() else {
                continue;
            };
            if matches!(command.as_str(), "import" | "try-import") {
                continue;
            }
            if command
                .split_once(':')
                .is_some_and(|(_, config)| config == "rbe")
            {
                found.push(format!("config rbe: {line}"));
            }
            for option in options.iter().filter(|word| word.starts_with("--")) {
                let (name, value) = option_value(option);
                let remote_strategy = is_strategy_option(name)
                    && value
                        .split(',')
                        .any(|part| part.rsplit('=').next() == Some("remote"));
                let remote_config = name == "config" && value == "rbe";
                if EXECUTOR_OPTIONS.contains(&name) || remote_strategy || remote_config {
                    found.push(line.to_owned());
                }
            }
        }
        found
    }

    #[test]
    fn the_rc_parse_finds_remote_executors() {
        let rc = "common:rbe --remote_executor=grpcs://x\n\
                  build --remote_default_exec_properties=OSFamily=Linux\n\
                  test --strategy=TestRunner=remote,local\n\
                  build --spawn_strategy=remote \\\n  --config=rbe\n\
                  # build --remote_executor=grpcs://y\n\
                  build --remote_cache=grpcs://x --noremote_upload_local_results\n\
                  build --spawn_strategy=worker,sandboxed,local\n";
        assert_eq!(
            executor_settings(rc).len(),
            6,
            "{:?}",
            executor_settings(rc)
        );
    }

    #[test]
    fn no_rc_the_preset_writes_or_the_repo_uses_defines_a_remote_executor() {
        for rc in [
            render(DEFAULT_REPO),
            render_cc_off(DEFAULT_REPO),
            include_str!("../../../.bazelrc").to_owned(),
        ] {
            assert_eq!(executor_settings(&rc), Vec::<String>::new());
        }
    }

    #[test]
    fn the_preset_sets_no_jvm_option() {
        for line in rendered_flag_lines(&render(DEFAULT_REPO)) {
            for word in line.split_whitespace() {
                let option = word.split('=').next().unwrap_or(word);
                assert!(
                    option != "--jvmopt" && option != "--test_jvmopt",
                    "{line} sets a JVM option"
                );
            }
        }
    }

    fn imports(text: &str) -> Vec<String> {
        joined_lines(text)
            .lines()
            .filter_map(|raw| workspace_import(raw.trim()))
            .collect()
    }

    #[test]
    fn imports_resolve_workspace_targets() {
        let text = "\u{feff}import %workspace%/a.bazelrc\r\n\
                    try-import \"%workspace%/b.bazelrc\"\n\
                    import \\\n  %workspace%/c.bazelrc\n\
                    # import %workspace%/d.bazelrc\n\
                    import /abs/e.bazelrc\n\
                    imports %workspace%/f.bazelrc\n\
                    try-import %workspace%/g.bazelrc # shared flags\n\
                    try-import %workspace%/h.bazelrc#old\n\
                    import \"%workspace%/my flags.bazelrc\"\n\
                    import %workspace%/i.bazelrc extra\n\
                    build --x\n";
        assert_eq!(
            imports(text),
            vec![
                "a.bazelrc",
                "b.bazelrc",
                "c.bazelrc",
                "g.bazelrc",
                "h.bazelrc",
                "my flags.bazelrc"
            ]
        );
    }

    #[test]
    fn import_state_reads_active_commented_and_absent() {
        let line = import_line();
        assert_eq!(line, "try-import %workspace%/.dx/bazelrc");
        let cases = [
            (
                "try-import '%workspace%/.dx/bazelrc'\r\n",
                ImportState::Active,
            ),
            (
                "try-import \\\n%workspace%/.dx/bazelrc\n",
                ImportState::Active,
            ),
            (
                "try-import %workspace%/.dx/bazelrc # dx preset\n",
                ImportState::Active,
            ),
            (
                "#  try-import %workspace%/.dx/bazelrc\n",
                ImportState::CommentedOut,
            ),
            (
                "# try-import %workspace%/.dx/bazelrc # off for now\n",
                ImportState::CommentedOut,
            ),
            ("import %workspace%/.dx/bazelrc\n", ImportState::Absent),
            ("build --x\n", ImportState::Absent),
        ];
        for (text, state) in cases {
            assert_eq!(import_state(text), state, "{text:?}");
        }
        assert_eq!(
            import_state(&format!("# {line}\n{line}\n")),
            ImportState::Active,
            "an active line wins over a commented-out one"
        );
    }

    #[test]
    fn flag_lines_skip_comments_and_blanks() {
        let flags = rendered_flag_lines(&render(DEFAULT_REPO));
        assert!(flags.contains("build:dx_build_dev --compilation_mode=fastbuild"));
        assert!(flags.contains("build --host_compilation_mode=fastbuild"));
        assert!(!flags.iter().any(|line| line.starts_with('#')));
        assert!(!flags.iter().any(String::is_empty));
    }

    #[test]
    fn collisions_ignore_imports_comments_and_blanks() {
        let rendered = render(DEFAULT_REPO);
        let root = "# comment\n\nimport %workspace%/.dx/bazelrc\ntry-import %workspace%/user.bazelrc\nbuild --verbose_failures\n";
        let collisions = owned_collisions_in_content(root, &rendered);
        assert_eq!(collisions, vec!["build --verbose_failures".to_owned()]);
        let clean = "import %workspace%/.dx/bazelrc\nbuild --jobs=2\n";
        assert_eq!(
            owned_collisions_in_content(clean, &rendered),
            Vec::<String>::new()
        );
        let blank = "# only\n\n";
        assert_eq!(
            owned_collisions_in_content(blank, &rendered),
            Vec::<String>::new()
        );
    }

    #[test]
    fn exempt_lines_are_not_a_collision() {
        let rendered = render(DEFAULT_REPO);
        for root in [
            "common --repo_env=DO_NOT_TRACK=1\n",
            "build --java_runtime_version=remotejdk_25\nbuild --tool_java_runtime_version=remotejdk_25\nbuild --java_language_version=17\nbuild --tool_java_language_version=17\n",
            "common:ci --remote_cache=grpcs://remote.buildbuddy.io\ncommon:ci --remote_cache_compression\ncommon:ci --remote_timeout=10m\ncommon:ci --remote_local_fallback\ncommon:ci --remote_retries=5\ncommon:ci-pr --noremote_upload_local_results\n",
            "common --remote_cache_compression\ncommon --remote_timeout=60s\n",
        ] {
            assert_eq!(
                owned_collisions_in_content(root, &rendered),
                Vec::<String>::new(),
                "{root}"
            );
        }
    }

    #[test]
    fn ci_flags_name_no_cache_and_apply_only_under_a_ci_config() {
        let ci = [
            &CI_CORRECTNESS_FLAGS[..],
            &CI_PERFORMANCE_FLAGS,
            &CI_RESOURCE_FLAGS,
        ];
        for entry in ci.iter().flat_map(|group| group.iter()) {
            let line = &entry.0;
            let command = line.split_once(' ').expect("flag").0;
            assert!(
                matches!(
                    command,
                    "common:ci" | "common:ci-pr" | "coverage:ci" | "test:ci"
                ),
                "{line}"
            );
            assert!(!line.contains("://"), "{line}");
        }
    }

    #[test]
    fn collisions_are_sorted_and_deduped() {
        let rendered = render(DEFAULT_REPO);
        let root =
            "test --test_output=errors\nbuild --verbose_failures\ntest --test_output=errors\n";
        let collisions = owned_collisions_in_content(root, &rendered);
        assert_eq!(
            collisions,
            vec![
                "build --verbose_failures".to_owned(),
                "test --test_output=errors".to_owned()
            ]
        );
    }

    #[test]
    fn collisions_match_whole_generated_lines_only() {
        let rendered = render(DEFAULT_REPO);
        for root in [
            "build --verbose_failures # why\n",
            "build  --verbose_failures\n",
            "build --verbose_failures --keep_going\n",
            "build --verbose_failures=\"x\"\n",
            "# build --verbose_failures \\\nbuild --verbose_failures\n",
            "build --foo \\\nbuild --verbose_failures\n",
            "build --verbose_failures\\",
            "\\",
        ] {
            assert!(
                owned_collisions_in_content(root, &rendered).is_empty(),
                "{root:?}"
            );
        }
        for root in [
            "build --verbose_failures\r\n",
            "  build --verbose_failures  \n",
            "\tbuild --verbose_failures",
            "build \\\n--verbose_failures\n",
            "build \\\r\n--verbose_failures\r\n",
            "\u{feff}build --verbose_failures\n",
        ] {
            assert_eq!(
                owned_collisions_in_content(root, &rendered),
                vec!["build --verbose_failures".to_owned()],
                "{root:?}"
            );
        }
    }
}
