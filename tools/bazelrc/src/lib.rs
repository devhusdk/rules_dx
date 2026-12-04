#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

pub const PRESET_BAZEL_VERSION: &str = env!("DX_PRESET_BAZEL_VERSION");

pub const PRESET_BAZEL_PIN: &str = env!("DX_PRESET_BAZEL_PIN");

pub const PRESET_DX_VERSION: &str = "0.0.0";

pub const CONSUMER_DIR: &str = ".dx/bazelrc";

pub const HEADER_MARKER: &str = "# Vendored Bazel execution preset -- GENERATED";

type Flag = (&'static str, &'static str);

const PATCHED_BAZEL_FLAGS: [Flag; 1] = [(
    "common --rules_dx_requires_patched_bazel",
    "Only the patched Bazel in .bazelversion knows this flag, so any other Bazel stops here.",
)];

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

const TOOLCHAIN_FLAGS: [Flag; 2] = [
    (
        "common --@rules_dx//config:toolchains=true",
        "Resolve the toolchains rules_dx registers for shared toolchain types.",
    ),
    (
        "common --experimental_propagate_custom_flag=@rules_dx//config:toolchains",
        "Resolve those toolchains for tools built in the exec configuration.",
    ),
];

// The version must equal `default_version` in python/pins.json, the interpreter rules_dx registers.
// Exec propagation matches the flag's own label, not the `//config:python_version` alias.
const PYTHON_FLAGS: [Flag; 3] = [
    (
        "common --@rules_dx//config:python_version=3.12",
        "Pick Python wheels for the interpreter rules_dx registers, not rules_python's default.",
    ),
    // rules_py's transition copies its version into rules_python's flag, so a different
    // rules_python default would fork every Python target into a second configuration.
    (
        "common --@@rules_python+//python/config_settings:python_version=3.12",
        "Keep rules_python's version flag on the same interpreter.",
    ),
    (
        "common --experimental_propagate_custom_flag=@@rules_py+//py/private/interpreter:python_version",
        "Pick the same wheels for Python tools built in the exec configuration.",
    ),
];

const COVERAGE_FLAGS: [Flag; 7] = [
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
        "coverage --enable_runfiles",
        "Coverage collectors read their inputs from a runfiles tree.",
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

const BUILD_PROFILES: [Flag; 7] = [
    (
        "build --host_compilation_mode=fastbuild",
        "Build host tools without optimization so builds finish sooner.",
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
        "build:dx_dev_remote --compilation_mode=fastbuild",
        "The dx_dev_remote config builds unoptimized on remote executors.",
    ),
    (
        "build:dx_toolchain --compilation_mode=fastbuild",
        "The dx_toolchain config builds toolchains unoptimized.",
    ),
];

const RUNFILES_FLAGS: [Flag; 1] = [(
    "build:windows --nobuild_runfile_links",
    "On Windows, build runfiles trees only for actions that run.",
)];

const WINDOWS_FLAGS: [Flag; 6] = [
    (
        "build:windows --enable_runfiles",
        "On Windows, give tests a runfiles directory instead of only a manifest.",
    ),
    (
        "common:windows --host_platform=@rules_dx//tools/platforms:windows_msvc_host",
        "On Windows, build host tools on the MSVC-ABI host so rustc and clang-cl agree on the ABI.",
    ),
    (
        "common:windows --extra_execution_platforms=@rules_dx//tools/platforms:windows_msvc_host,@rules_dx//tools/platforms:host",
        "On Windows, prefer the MSVC-ABI host for actions and keep the plain host as a fallback.",
    ),
    (
        "common:windows --experimental_override_platform_cpu_name=@rules_dx//tools/platforms:windows_msvc_host=wx",
        "On Windows, name the MSVC-ABI host output directory wx.",
    ),
    (
        "build:windows --features=-gcc_coverage_map_format",
        "On Windows, turn off gcov coverage maps.",
    ),
    (
        "build:windows --per_file_copt=.*compiler-rt/lib/profile/.*@-D__MINGW_EXTENSION=",
        "On Windows, build the LLVM profile runtime without MinGW extensions.",
    ),
];

const MACOS_FLAGS: [Flag; 4] = [
    (
        "common:macos --macos_minimum_os=14.0",
        "On macOS, target macOS 14.0 so Xcode, LLVM and rustc agree on a deployment target that does not depend on the host's Xcode.",
    ),
    (
        "common:macos --host_macos_minimum_os=14.0",
        "On macOS, build host tools for macOS 14.0 too.",
    ),
    (
        "common:macos --action_env=MACOSX_DEPLOYMENT_TARGET=14.0",
        "On macOS, give Cargo build scripts the same macOS 14.0 deployment target so cc-rs matches the toolchain.",
    ),
    (
        "common:macos --host_action_env=MACOSX_DEPLOYMENT_TARGET=14.0",
        "On macOS, give host-tool Cargo build scripts the same macOS 14.0 deployment target.",
    ),
];

const JVM_FLAGS: [Flag; 3] = [
    (
        "build --java_runtime_version=remotejdk_25",
        "Run Java targets on the downloaded JDK 25, not a host JDK.",
    ),
    (
        "build --tool_java_runtime_version=remotejdk_25",
        "Run Java build tools on the downloaded JDK 25.",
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
        "On macOS, run persistent workers in a sandbox too. Windows runs them unsandboxed, since a JVM worker cannot load its JDK from a Windows worker sandbox.",
    ),
];

const CI_CORRECTNESS_FLAGS: [Flag; 3] = [
    (
        "common:ci --lockfile_mode=error",
        "Under --config=ci, fail when MODULE.bazel.lock is out of date.",
    ),
    (
        "common:ci --repo_env=JAVA_HOME=dx-no-local-jdk",
        "Under --config=ci, skip probing the host JDK for @local_jdk.",
    ),
    (
        "common:ci --nobuild_runfile_links",
        "Under --config=ci, build runfiles trees only for actions that run.",
    ),
];

const TELEMETRY_FLAGS: [Flag; 1] = [(
    "common --repo_env=DO_NOT_TRACK=1",
    "Opt out of aspect_tools_telemetry usage reports.",
)];

const RESOURCE_FLAGS: [Flag; 12] = [
    (
        "startup --host_jvm_args=-XX:MaxHeapFreeRatio=30",
        "Let the Bazel server return unused heap to the system sooner.",
    ),
    (
        "startup --host_jvm_args=-XX:MinHeapFreeRatio=10",
        "Keep little spare heap after a garbage collection.",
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
        "startup --max_idle_secs=900",
        "Stop a Bazel server after 15 idle minutes.",
    ),
    (
        "startup --shutdown_on_low_sys_mem",
        "Stop an idle Bazel server when the host runs low on memory.",
    ),
    (
        "common --experimental_disk_cache_gc_max_age=14d",
        "Drop disk cache entries unused for 14 days.",
    ),
    (
        "common --experimental_disk_cache_gc_max_size=20G",
        "Keep the disk cache under 20 GB.",
    ),
    (
        "common --repo_contents_cache_gc_max_age=3d",
        "Drop repository contents cache entries unused for 3 days.",
    ),
    (
        "build --experimental_shrink_worker_pool",
        "Shrink persistent worker pools when memory runs low.",
    ),
    (
        "build --experimental_total_worker_memory_limit_mb=4096",
        "Cap the memory of all persistent workers together at 4 GB.",
    ),
];

const CI_PERFORMANCE_FLAGS: [Flag; 12] = [
    (
        "common:ci --jobs=64",
        "Under --config=ci, run 64 actions at once, since remote cache hits hold job slots.",
    ),
    (
        "common:ci --remote_cache_compression",
        "Under --config=ci, compress remote cache transfers.",
    ),
    (
        "common:ci --experimental_remote_cache_compression_threshold=100",
        "Under --config=ci, send blobs under 100 bytes uncompressed.",
    ),
    (
        "common:ci --remote_timeout=10m",
        "Under --config=ci, allow a remote cache call 10 minutes.",
    ),
    (
        "common:ci --remote_local_fallback",
        "Under --config=ci, build locally when the remote cache fails.",
    ),
    (
        "common:ci --incompatible_remote_local_fallback_for_remote_cache",
        "Under --config=ci, build locally when the remote cache cannot be reached, instead of failing the action.",
    ),
    (
        "common:ci --remote_retries=5",
        "Under --config=ci, retry a failed remote cache call 5 times.",
    ),
    (
        "common:ci --experimental_remote_cache_eviction_retries=5",
        "Under --config=ci, rebuild 5 times when the remote cache evicts an input.",
    ),
    (
        "common:ci --loading_phase_threads=32",
        "Under --config=ci, look up 32 repositories at once, since each remote contents cache lookup waits on the network.",
    ),
    (
        "common:ci --remote_max_connections=200",
        "Under --config=ci, open up to 200 remote connections, since cache checks queue behind the default 100.",
    ),
    (
        "common:ci --remote_download_toplevel",
        "Under --config=ci, download only the outputs the command names, not every cached intermediate.",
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
        "Under --config=ci, keep no local disk cache, since the runner disk is small and the remote cache serves hits.",
    ),
    (
        "common:ci --repo_contents_cache_gc_max_age=60d",
        "Under --config=ci, drop repository contents cache entries unused for 60 days.",
    ),
];

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Layer {
    Correctness,
    Performance,
    Resources,
}

impl Layer {
    pub const ALL: [Layer; 3] = [Layer::Correctness, Layer::Performance, Layer::Resources];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Layer::Correctness => "correctness",
            Layer::Performance => "performance",
            Layer::Resources => "resources",
        }
    }

    #[must_use]
    pub fn file_name(self) -> &'static str {
        match self {
            Layer::Correctness => "correctness.bazelrc",
            Layer::Performance => "performance.bazelrc",
            Layer::Resources => "resources.bazelrc",
        }
    }

    fn summary(self) -> &'static str {
        match self {
            Layer::Correctness => "flags that change what a build or test produces.",
            Layer::Performance => "build speed and the dx compilation configs.",
            Layer::Resources => "memory, CPU and cache limits for the host.",
        }
    }

    fn groups(self) -> &'static [&'static [Flag]] {
        match self {
            Layer::Correctness => &[
                &PATCHED_BAZEL_FLAGS,
                &UPSTREAM_FLAGS,
                &TOOLCHAIN_FLAGS,
                &PYTHON_FLAGS,
                &COVERAGE_FLAGS,
                &RUNFILES_FLAGS,
                &WINDOWS_FLAGS,
                &MACOS_FLAGS,
                &JVM_FLAGS,
                &WORKER_FLAGS,
                &TELEMETRY_FLAGS,
                &CI_CORRECTNESS_FLAGS,
            ],
            Layer::Performance => &[&BUILD_PROFILES, &CI_PERFORMANCE_FLAGS],
            Layer::Resources => &[&RESOURCE_FLAGS, &CI_RESOURCE_FLAGS],
        }
    }

    fn flags(self) -> impl Iterator<Item = &'static Flag> {
        self.groups().iter().flat_map(|group| group.iter())
    }
}

pub const DEFAULT_REPO: &str = "rules_dx";

#[must_use]
pub fn render_layer(layer: Layer, repo: &str) -> String {
    render_layer_with(layer, repo, None)
}

fn warnings_flag(repo: &str, on: bool) -> String {
    format!("common --@{repo}//config:warnings_as_errors={on}")
}

fn config_tier_flag(repo: &str, strict: bool) -> String {
    let name = if strict { "strict" } else { "standard" };
    format!("common --@{repo}//config:config_tier={name}")
}

const WARNINGS_COMMENT: &str = "Compiler warnings fail the build under the strict profile.";

#[must_use]
pub fn render_layer_with(layer: Layer, repo: &str, warnings_as_errors: Option<bool>) -> String {
    let mut out = format!(
        "{HEADER_MARKER}, do not edit.\n\
         # Regenerate: `tools/dx init --apply`.\n\
         # Layer {}: {}\n",
        layer.name(),
        layer.summary()
    );
    for (flag, comment) in layer.flags() {
        out.push('\n');
        out.push_str("# ");
        out.push_str(comment);
        out.push('\n');
        out.push_str(&flag.replace("@rules_dx//", &format!("@{repo}//")));
        out.push('\n');
    }
    if let (Layer::Correctness, Some(on)) = (layer, warnings_as_errors) {
        writeln!(
            out,
            "\n# {WARNINGS_COMMENT}\n{}\n{}",
            warnings_flag(repo, on),
            config_tier_flag(repo, on)
        )
        .unwrap_or_default();
    }
    out
}

const CC_OFF_FLAGS: [&str; 5] = [
    "common:linux --repo_env=DX_CC_TOOLCHAINS=off",
    "common:linux --repo_env=BAZEL_DO_NOT_DETECT_CPP_TOOLCHAIN=1",
    "common:macos --repo_env=DX_CC_TOOLCHAINS=off",
    "common:macos --repo_env=BAZEL_DO_NOT_DETECT_CPP_TOOLCHAIN=1",
    "common:macos --repo_env=BAZEL_NO_APPLE_CPP_TOOLCHAIN=1",
];

/// The correctness lines of a workspace whose families need no C or C++ toolchain.
#[must_use]
pub fn render_cc_off(repo: &str) -> String {
    let mut out = String::from("\n# No family needs a C or C++ toolchain.\n");
    for flag in CC_OFF_FLAGS {
        out.push_str(&flag.replace("@rules_dx//", &format!("@{repo}//")));
        out.push('\n');
    }
    out
}

#[must_use]
pub fn layer_warnings_as_errors(text: &str) -> Option<bool> {
    normalized(text).lines().find_map(|line| {
        let (flag, value) = line.split_once("config:warnings_as_errors=")?;
        flag.starts_with("common --@").then_some(())?;
        value.trim().parse().ok()
    })
}

#[must_use]
pub fn render_all(repo: &str) -> String {
    Layer::ALL
        .iter()
        .map(|layer| render_layer(*layer, repo))
        .collect()
}

#[must_use]
pub fn import_line(dir: &str, layer: Layer) -> String {
    format!("try-import %workspace%/{dir}/{}", layer.file_name())
}

const USER_BAZELRC: &str = "user.bazelrc";
const USER_IMPORT: &str = "try-import %workspace%/user.bazelrc";

pub const IMPORT_COMMENT: &str = "# dx Bazel preset; comment out an import to drop that layer.";

fn normalized(text: &str) -> String {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace('\r', "")
}

#[must_use]
pub fn is_generated(text: &str) -> bool {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .starts_with(HEADER_MARKER)
}

#[must_use]
pub fn layer_is_current(text: &str, layer: Layer, repo: &str) -> bool {
    [None, Some(false), Some(true)]
        .into_iter()
        .any(|pin| layer_is_current_with(text, layer, repo, pin))
}

#[must_use]
pub fn layer_is_current_with(
    text: &str,
    layer: Layer,
    repo: &str,
    warnings_as_errors: Option<bool>,
) -> bool {
    normalized(text) == render_layer_with(layer, repo, warnings_as_errors)
}

#[must_use]
pub fn prepend_imports(text: &str, dir: &str, layers: &[Layer]) -> String {
    let (bom, rest) = match text.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", text),
    };
    let eol = if rest.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::from(bom);
    out.push_str(IMPORT_COMMENT);
    out.push_str(eol);
    for layer in layers {
        out.push_str(&import_line(dir, *layer));
        out.push_str(eol);
    }
    if !rest.is_empty() {
        out.push_str(eol);
        out.push_str(rest);
    }
    if !rest.lines().any(|line| line.contains(USER_BAZELRC)) {
        if !rest.is_empty() && !rest.ends_with('\n') {
            out.push_str(eol);
        }
        out.push_str(eol);
        out.push_str(USER_IMPORT);
        out.push_str(eol);
    }
    out
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportState {
    Active,
    CommentedOut,
    Absent,
}

fn unquote(word: &str) -> &str {
    ['"', '\'']
        .into_iter()
        .find_map(|quote| word.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(word)
}

fn joined_lines(text: &str) -> String {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\\\r\n", "")
        .replace("\\\n", "")
}

#[must_use]
pub fn workspace_import(line: &str) -> Option<String> {
    let rest = line
        .strip_prefix("import")
        .or_else(|| line.strip_prefix("try-import"))?;
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let target = unquote(rest.trim());
    target
        .strip_prefix("%workspace%/")
        .map(|rel| rel.trim_start_matches('/').to_owned())
}

#[must_use]
pub fn bazelrc_imports(text: &str) -> Vec<String> {
    joined_lines(text)
        .lines()
        .filter_map(|raw| workspace_import(raw.trim()))
        .collect()
}

#[must_use]
pub fn layer_import_state(text: &str, dir: &str) -> [(Layer, ImportState); 3] {
    let joined = joined_lines(text);
    let mut active = BTreeSet::new();
    let mut commented = BTreeSet::new();
    for raw in joined.lines() {
        let line = raw.trim();
        let (body, set) = match line.strip_prefix('#') {
            Some(body) => (body.trim(), &mut commented),
            None => (line, &mut active),
        };
        if body.split_whitespace().next() != Some("try-import") {
            continue;
        }
        if let Some(target) = workspace_import(body) {
            set.insert(target);
        }
    }
    Layer::ALL.map(|layer| {
        let rel = format!("{dir}/{}", layer.file_name());
        let state = if active.contains(&rel) {
            ImportState::Active
        } else if commented.contains(&rel) {
            ImportState::CommentedOut
        } else {
            ImportState::Absent
        };
        (layer, state)
    })
}

#[must_use]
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
pub fn collision_lines(rendered: &str) -> BTreeSet<String> {
    let mut lines = rendered_flag_lines(rendered);
    let exempt = [
        &TELEMETRY_FLAGS[..],
        &JVM_FLAGS,
        &CI_CORRECTNESS_FLAGS,
        &CI_PERFORMANCE_FLAGS,
        &CI_RESOURCE_FLAGS,
    ];
    for (line, _) in exempt.iter().flat_map(|group| group.iter()) {
        lines.remove(*line);
    }
    lines
}

#[must_use]
pub fn owned_collisions_in_content(root_content: &str, rendered: &str) -> Vec<String> {
    let owned = collision_lines(rendered);
    let joined = root_content.replace("\\\r\n", "").replace("\\\n", "");
    let mut collisions = Vec::new();
    for raw in joined.lines() {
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

#[must_use]
pub fn preset_paths(workspace: &Path, dir: &str) -> Vec<(Layer, PathBuf)> {
    Layer::ALL
        .iter()
        .map(|layer| (*layer, workspace.join(dir).join(layer.file_name())))
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PresetError {
    OwnedCollision { lines: String },
}

impl std::fmt::Display for PresetError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OwnedCollision { lines } => write!(
                formatter,
                "preset.update: root .bazelrc duplicates preset lines; reconcile (remove owned duplicates, keep project overrides explicit): {lines}"
            ),
        }
    }
}

impl std::error::Error for PresetError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_pin_is_rendered_read_back_and_absent_by_default() {
        let plain = render_layer(Layer::Correctness, "my_dx");
        assert_eq!(layer_warnings_as_errors(&plain), None);
        for on in [true, false] {
            let text = render_layer_with(Layer::Correctness, "my_dx", Some(on));
            assert!(text.contains(&format!(
                "common --@my_dx//config:warnings_as_errors={on}\n"
            )));
            assert_eq!(layer_warnings_as_errors(&text), Some(on));
            let profile = if on { "strict" } else { "standard" };
            assert!(text.contains(&format!("common --@my_dx//config:config_tier={profile}\n")));
            assert!(layer_is_current_with(
                &text,
                Layer::Correctness,
                "my_dx",
                Some(on)
            ));
            assert!(!layer_is_current_with(
                &text,
                Layer::Correctness,
                "my_dx",
                Some(!on)
            ));
            assert!(layer_is_current(&text, Layer::Correctness, "my_dx"));
        }
        let perf = render_layer_with(Layer::Performance, DEFAULT_REPO, Some(true));
        assert_eq!(perf, render_layer(Layer::Performance, DEFAULT_REPO));
    }

    fn flag_sequence(rendered: &str) -> Vec<&str> {
        rendered
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect()
    }

    fn option_value(option: &str) -> (&str, &str) {
        let option = option.trim_start_matches('-');
        match option.split_once('=') {
            Some((name, value)) => (name, value),
            None => match option.strip_prefix("no") {
                Some(name) => (name, "false"),
                None => (option, "true"),
            },
        }
    }

    #[test]
    fn host_config_lines_are_not_overridden_by_plain_lines() {
        let rendered = render_all(DEFAULT_REPO);
        let lines: Vec<(&str, &str)> = flag_sequence(&rendered)
            .into_iter()
            .filter_map(|line| line.split_once(' '))
            .collect();
        for (command, option) in &lines {
            let Some((_, host)) = command.split_once(':') else {
                continue;
            };
            if !["linux", "macos", "windows"].contains(&host) {
                continue;
            }
            let (name, value) = option_value(option);
            let clash = lines.iter().find(|(other_command, other_option)| {
                let (other_name, other_value) = option_value(other_option);
                !other_command.contains(':') && other_name == name && other_value != value
            });
            assert_eq!(clash, None, "{command} {option}");
        }
    }

    #[test]
    fn prepend_imports_keeps_bom_eol_and_rest() {
        let all = Layer::ALL;
        let crlf = prepend_imports("\u{feff}build --x\r\n", CONSUMER_DIR, &all);
        assert!(crlf.starts_with("\u{feff}# dx Bazel preset"));
        assert!(crlf.ends_with("\r\n\r\nbuild --x\r\n\r\ntry-import %workspace%/user.bazelrc\r\n"));
        assert!(!crlf.replace("\r\n", "").contains('\n'));
        let lf = prepend_imports("build --x\n", CONSUMER_DIR, &all);
        assert!(lf.ends_with("\n\nbuild --x\n\ntry-import %workspace%/user.bazelrc\n"));
        let kept = prepend_imports("try-import %workspace%/user.bazelrc\n", CONSUMER_DIR, &all);
        assert_eq!(kept.matches("user.bazelrc").count(), 1);
        let empty = prepend_imports("", CONSUMER_DIR, &all);
        assert_eq!(empty.lines().count(), 3 + all.len());
        assert!(
            empty
                .trim_end()
                .ends_with("try-import %workspace%/user.bazelrc")
        );
        for (_, state) in layer_import_state(&lf, CONSUMER_DIR) {
            assert_eq!(state, ImportState::Active);
        }
    }

    #[test]
    fn generated_and_current_ignore_bom_and_crlf() {
        for layer in Layer::ALL {
            let text = render_layer(layer, DEFAULT_REPO);
            assert!(is_generated(&text));
            assert!(layer_is_current(&text, layer, DEFAULT_REPO));
            assert!(layer_is_current(
                &text.replace('\n', "\r\n"),
                layer,
                DEFAULT_REPO
            ));
            assert!(layer_is_current(
                &format!("\u{feff}{text}"),
                layer,
                DEFAULT_REPO
            ));
            assert!(!layer_is_current(
                &format!("{text}x\n"),
                layer,
                DEFAULT_REPO
            ));
        }
        assert!(!is_generated("build --x\n"));
    }

    #[test]
    fn labels_follow_the_repo_name() {
        let text = render_layer(Layer::Correctness, "my_dx");
        assert!(text.contains(
            "common:windows --host_platform=@my_dx//tools/platforms:windows_msvc_host\n"
        ));
        assert!(text.contains(
            "common:windows --extra_execution_platforms=@my_dx//tools/platforms:windows_msvc_host,@my_dx//tools/platforms:host\n"
        ));
        assert!(!text.contains("@rules_dx//"));
        assert!(layer_is_current(&text, Layer::Correctness, "my_dx"));
        assert!(!layer_is_current(&text, Layer::Correctness, DEFAULT_REPO));
    }

    #[test]
    fn python_version_is_the_pinned_interpreter() {
        let pins = include_str!("../../../python/pins.json");
        for (line, _) in &PYTHON_FLAGS[..2] {
            let version = line.rsplit('=').next().unwrap_or_default();
            assert!(
                pins.contains(&format!("\"default_version\": \"{version}\"")),
                "{line} does not match python/pins.json"
            );
        }
    }

    #[test]
    fn pins_track_canonical_versions() {
        assert_eq!(PRESET_DX_VERSION, "0.0.0");
    }

    #[test]
    fn layer_flags_snapshot() {
        assert_eq!(
            flag_sequence(&render_layer(Layer::Correctness, DEFAULT_REPO)),
            [
                "common --rules_dx_requires_patched_bazel",
                "build --verbose_failures",
                "test --test_output=errors",
                "test --test_verbose_timeout_warnings",
                "common --@rules_dx//config:toolchains=true",
                "common --experimental_propagate_custom_flag=@rules_dx//config:toolchains",
                "common --@rules_dx//config:python_version=3.12",
                "common --@@rules_python+//python/config_settings:python_version=3.12",
                "common --experimental_propagate_custom_flag=@@rules_py+//py/private/interpreter:python_version",
                "common --enable_platform_specific_config",
                "coverage --test_env=GENERATE_LLVM_LCOV=1",
                "coverage --combined_report=lcov",
                "coverage --test_tag_filters=-no-coverage",
                "coverage --enable_runfiles",
                "coverage --instrumentation_filter=^//",
                "coverage --instrument_test_targets",
                "build:windows --nobuild_runfile_links",
                "build:windows --enable_runfiles",
                "common:windows --host_platform=@rules_dx//tools/platforms:windows_msvc_host",
                "common:windows --extra_execution_platforms=@rules_dx//tools/platforms:windows_msvc_host,@rules_dx//tools/platforms:host",
                "common:windows --experimental_override_platform_cpu_name=@rules_dx//tools/platforms:windows_msvc_host=wx",
                "build:windows --features=-gcc_coverage_map_format",
                "build:windows --per_file_copt=.*compiler-rt/lib/profile/.*@-D__MINGW_EXTENSION=",
                "common:macos --macos_minimum_os=14.0",
                "common:macos --host_macos_minimum_os=14.0",
                "common:macos --action_env=MACOSX_DEPLOYMENT_TARGET=14.0",
                "common:macos --host_action_env=MACOSX_DEPLOYMENT_TARGET=14.0",
                "build --java_runtime_version=remotejdk_25",
                "build --tool_java_runtime_version=remotejdk_25",
                "build --tool_java_language_version=17",
                "build:linux --worker_sandboxing",
                "build:macos --worker_sandboxing",
                "common --repo_env=DO_NOT_TRACK=1",
                "common:ci --lockfile_mode=error",
                "common:ci --repo_env=JAVA_HOME=dx-no-local-jdk",
                "common:ci --nobuild_runfile_links",
            ]
        );
        assert_eq!(
            flag_sequence(&render_layer(Layer::Performance, DEFAULT_REPO)),
            [
                "build --host_compilation_mode=fastbuild",
                "build:dx_build_debug --compilation_mode=dbg",
                "build:dx_build_dev --compilation_mode=fastbuild",
                "build:dx_build_release --compilation_mode=opt",
                "build:dx_build_release --host_compilation_mode=opt",
                "build:dx_dev_remote --compilation_mode=fastbuild",
                "build:dx_toolchain --compilation_mode=fastbuild",
                "common:ci --jobs=64",
                "common:ci --remote_cache_compression",
                "common:ci --experimental_remote_cache_compression_threshold=100",
                "common:ci --remote_timeout=10m",
                "common:ci --remote_local_fallback",
                "common:ci --incompatible_remote_local_fallback_for_remote_cache",
                "common:ci --remote_retries=5",
                "common:ci --experimental_remote_cache_eviction_retries=5",
                "common:ci --loading_phase_threads=32",
                "common:ci --remote_max_connections=200",
                "common:ci --remote_download_toplevel",
                "common:ci-pr --noremote_upload_local_results",
            ]
        );
        assert_eq!(
            flag_sequence(&render_layer(Layer::Resources, DEFAULT_REPO)),
            [
                "startup --host_jvm_args=-XX:MaxHeapFreeRatio=30",
                "startup --host_jvm_args=-XX:MinHeapFreeRatio=10",
                "startup --host_jvm_args=-XX:MaxRAMPercentage=50",
                "common --local_resources=memory=HOST_RAM*.25",
                "common --local_resources=cpu=HOST_CPUS*.75",
                "startup --max_idle_secs=900",
                "startup --shutdown_on_low_sys_mem",
                "common --experimental_disk_cache_gc_max_age=14d",
                "common --experimental_disk_cache_gc_max_size=20G",
                "common --repo_contents_cache_gc_max_age=3d",
                "build --experimental_shrink_worker_pool",
                "build --experimental_total_worker_memory_limit_mb=4096",
                "common:ci --local_resources=cpu=HOST_CPUS",
                "common:ci --disk_cache=",
                "common:ci --repo_contents_cache_gc_max_age=60d",
            ]
        );
    }

    #[test]
    fn every_layer_starts_with_the_shared_header() {
        for layer in Layer::ALL {
            let rendered = render_layer(layer, DEFAULT_REPO);
            let mut lines = rendered.lines();
            assert_eq!(
                lines.next(),
                Some("# Vendored Bazel execution preset -- GENERATED, do not edit.")
            );
            assert_eq!(lines.next(), Some("# Regenerate: `tools/dx init --apply`."));
            assert_eq!(
                lines.next(),
                Some(format!("# Layer {}: {}", layer.name(), layer.summary()).as_str())
            );
            assert!(rendered.starts_with(HEADER_MARKER));
            assert!(rendered.ends_with('\n'));
            assert!(!rendered.ends_with("\n\n"));
            assert!(!rendered.contains('\r'));
            assert_eq!(layer.file_name(), format!("{}.bazelrc", layer.name()));
        }
    }

    #[test]
    fn every_flag_line_has_a_comment_directly_above() {
        for layer in Layer::ALL {
            let rendered = render_layer(layer, DEFAULT_REPO);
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
                assert!(above.starts_with("# "), "{layer:?}: {line} has no comment");
                let below = lines.get(index + 1).copied().unwrap_or_default();
                assert!(
                    !below.starts_with('#'),
                    "{layer:?}: {line} comment is below"
                );
            }
            for (_, comment) in layer.flags() {
                assert!(!comment.contains('\n'), "{comment}");
                assert!(!comment.contains(':'), "{comment}");
            }
        }
    }

    #[test]
    fn layers_partition_all_flags_in_original_order() {
        let mut seen = BTreeSet::new();
        let mut total = 0;
        for layer in Layer::ALL {
            for (flag, _) in layer.flags() {
                assert!(seen.insert(*flag), "{flag} is in two layers");
                total += 1;
            }
        }
        assert_eq!(total, 70);
        assert_eq!(rendered_flag_lines(&render_all(DEFAULT_REPO)).len(), 70);
        let options = |layer: Layer| -> BTreeSet<String> {
            layer
                .flags()
                .map(|(flag, _)| {
                    let option = flag.split_once(' ').map_or(*flag, |(_, rest)| rest);
                    option.split('=').next().unwrap_or(option).to_owned()
                })
                .collect()
        };
        for (left, right) in [
            (Layer::Correctness, Layer::Performance),
            (Layer::Correctness, Layer::Resources),
            (Layer::Performance, Layer::Resources),
        ] {
            assert!(
                options(left).is_disjoint(&options(right)),
                "{left:?} and {right:?} set the same option"
            );
        }
        assert_eq!(
            render_all(DEFAULT_REPO),
            Layer::ALL
                .map(|layer| render_layer(layer, DEFAULT_REPO))
                .concat(),
            "render_all keeps import order"
        );
    }

    #[test]
    fn no_layer_enables_the_remote_circuit_breaker() {
        // The breaker also counts remote downloader failures, so a burst of empty
        // downloader blobs once disabled every action cache lookup for the job.
        for layer in [Layer::Correctness, Layer::Performance, Layer::Resources] {
            let rendered = render_layer(layer, DEFAULT_REPO);
            assert!(
                !rendered.contains("circuit_breaker"),
                "{} sets a circuit breaker flag:\n{rendered}",
                layer.file_name()
            );
        }
    }

    #[test]
    fn no_layer_sets_a_jvm_option() {
        for layer in Layer::ALL {
            for warnings in [None, Some(true), Some(false)] {
                let rendered = render_layer_with(layer, DEFAULT_REPO, warnings);
                for line in rendered_flag_lines(&rendered) {
                    for word in line.split_whitespace() {
                        let option = word.split('=').next().unwrap_or(word);
                        assert!(
                            option != "--jvmopt" && option != "--test_jvmopt",
                            "{layer:?}: {line} sets a JVM option"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn imports_resolve_workspace_targets() {
        let text = "\u{feff}import %workspace%/a.bazelrc\r\n\
                    try-import \"%workspace%/b.bazelrc\"\n\
                    import \\\n  %workspace%/c.bazelrc\n\
                    # import %workspace%/d.bazelrc\n\
                    import /abs/e.bazelrc\n\
                    imports %workspace%/f.bazelrc\n\
                    build --x\n";
        assert_eq!(
            bazelrc_imports(text),
            vec!["a.bazelrc", "b.bazelrc", "c.bazelrc"]
        );
    }

    #[test]
    fn import_state_reads_active_commented_and_absent() {
        let lines: Vec<String> = Layer::ALL
            .iter()
            .map(|layer| import_line(CONSUMER_DIR, *layer))
            .collect();
        assert_eq!(
            lines[0],
            "try-import %workspace%/.dx/bazelrc/correctness.bazelrc"
        );
        let text = format!(
            "{}\r\n#  {}\nbuild --x\n",
            lines[0]
                .replace("try-import ", "try-import '")
                .replace(".bazelrc", ".bazelrc'"),
            lines[1]
        );
        assert_eq!(
            layer_import_state(&text, CONSUMER_DIR),
            [
                (Layer::Correctness, ImportState::Active),
                (Layer::Performance, ImportState::CommentedOut),
                (Layer::Resources, ImportState::Absent),
            ]
        );
        let continued = "try-import \\\n%workspace%/.dx/bazelrc/resources.bazelrc\n";
        assert_eq!(
            layer_import_state(continued, CONSUMER_DIR)[2],
            (Layer::Resources, ImportState::Active)
        );
        let plain = "import %workspace%/.dx/bazelrc/resources.bazelrc\n";
        assert_eq!(
            layer_import_state(plain, CONSUMER_DIR)[2].1,
            ImportState::Absent
        );
        let both = format!("# {}\n{}\n", lines[2], lines[2]);
        assert_eq!(
            layer_import_state(&both, CONSUMER_DIR)[2].1,
            ImportState::Active,
            "an active line wins over a commented-out one"
        );
    }

    #[test]
    fn flag_lines_skip_comments_and_blanks() {
        let flags = rendered_flag_lines(&render_all(DEFAULT_REPO));
        assert!(flags.contains("build:dx_build_dev --compilation_mode=fastbuild"));
        assert!(flags.contains("build --host_compilation_mode=fastbuild"));
        assert_eq!(flags.len(), 70);
        assert!(!flags.iter().any(|line| line.starts_with('#')));
        assert!(!flags.iter().any(String::is_empty));
    }

    #[test]
    fn collisions_ignore_imports_comments_and_blanks() {
        let rendered = render_all(DEFAULT_REPO);
        let root = "# comment\n\nimport %workspace%/.dx/bazelrc/correctness.bazelrc\ntry-import %workspace%/user.bazelrc\nbuild --verbose_failures\n";
        let collisions = owned_collisions_in_content(root, &rendered);
        assert_eq!(collisions, vec!["build --verbose_failures".to_owned()]);
        let clean = "import %workspace%/.dx/bazelrc/correctness.bazelrc\nbuild --@rules_rust//rust/settings:extra_rustc_flags=--deny=warnings\n";
        assert_eq!(
            owned_collisions_in_content(clean, &rendered),
            [] as [String; 0]
        );
        let blank = "# only\n\n";
        assert_eq!(
            owned_collisions_in_content(blank, &rendered),
            [] as [String; 0]
        );
    }

    #[test]
    fn telemetry_opt_out_is_not_a_collision() {
        let rendered = render_all(DEFAULT_REPO);
        let root = "common --repo_env=DO_NOT_TRACK=1\n";
        assert_eq!(
            owned_collisions_in_content(root, &rendered),
            [] as [String; 0]
        );
    }

    #[test]
    fn jdk_lines_are_not_a_collision() {
        let rendered = render_all(DEFAULT_REPO);
        let root = "build --java_runtime_version=remotejdk_25\nbuild --tool_java_runtime_version=remotejdk_25\nbuild --tool_java_language_version=17\n";
        assert_eq!(
            owned_collisions_in_content(root, &rendered),
            [] as [String; 0]
        );
    }

    #[test]
    fn ci_config_lines_are_not_a_collision() {
        let rendered = render_all(DEFAULT_REPO);
        let root = "common:ci --remote_cache=grpcs://remote.buildbuddy.io\ncommon:ci --remote_cache_compression\ncommon:ci --remote_timeout=10m\ncommon:ci --remote_local_fallback\ncommon:ci --remote_retries=5\ncommon:ci-pr --noremote_upload_local_results\n";
        assert_eq!(
            owned_collisions_in_content(root, &rendered),
            [] as [String; 0]
        );
    }

    #[test]
    fn ci_flags_name_no_cache_and_apply_only_under_a_ci_config() {
        let ci = [
            &CI_CORRECTNESS_FLAGS[..],
            &CI_PERFORMANCE_FLAGS,
            &CI_RESOURCE_FLAGS,
        ];
        for (line, _) in ci.iter().flat_map(|group| group.iter()) {
            let command = line.split_once(' ').expect("flag").0;
            assert!(
                command == "common:ci" || command == "common:ci-pr",
                "{line}"
            );
            assert!(!line.contains("://"), "{line}");
        }
    }

    #[test]
    fn collisions_are_sorted_and_deduped() {
        let rendered = render_all(DEFAULT_REPO);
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
        let rendered = render_all(DEFAULT_REPO);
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
        ] {
            assert_eq!(
                owned_collisions_in_content(root, &rendered),
                vec!["build --verbose_failures".to_owned()],
                "{root:?}"
            );
        }
    }
}
