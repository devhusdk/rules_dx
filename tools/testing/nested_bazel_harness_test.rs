//! Offline self-tests of the nested Bazel harness: the pinned binary runs without bazelisk, a locked consumer resolves `rules_dx` extensions from its repository cache sets, and nested servers stop with their test binary, and a restarted server refetches no repository rule unless its declared environment changed, which the probe proves the guard catches, a consumer cannot load an internal `.bzl`, a consumer with only the `rules_dx` dependency resolves every toolchain rules_dx registers, a root-only extension warns about the tags a dependency sets, and a consumer fetches the toolchain repositories of no migrated language it does not use, and a root that changes the default Dart SDK without registering the SDK hub fails naming `register_toolchains`.

use std::time::Duration;

use dx_nested as nested;
use dx_testing::{read_runfiles, resolve_runfiles, run};
use {dx_nested::Case, dx_testing::rlocation};

/// The facts key `rules_py`'s `python_interpreters` extension stores its SHA256SUMS under.
const PYTHON_FACTS: &str = "@@rules_py+//py:extensions.bzl%python_interpreters";

/// Starts the harness consumer with its checked-in lock.
fn locked_consumer(name: &str) -> (Case, String) {
    let case = nested::harness_consumer(name);
    case.use_lock("harness");
    let lock = if nested::recording() {
        String::new()
    } else {
        dx_testing::read_text(&case.root().join("MODULE.bazel.lock"))
    };
    (case, lock)
}

#[test]
fn seeded_consumer_resolves_python_interpreters_offline() {
    let (case, lock) = locked_consumer("seed");
    let run = case.bazel(nested::HARNESS_QUERY);
    assert!(run.status.success(), "{}", run.combined());
    if nested::recording() {
        return;
    }

    assert_eq!(
        dx_testing::read_text(&case.root().join("MODULE.bazel.lock")),
        lock,
        "the offline run rewrote the consumer lock"
    );
    let lock: serde_json::Value = serde_json::from_str(&lock).expect("lock json");
    assert!(
        lock["facts"].get(PYTHON_FACTS).is_some(),
        "the consumer lock lost the python_interpreters facts: {lock}"
    );
}

fn dep() -> String {
    let version = dx_testing::rules_dx_source()
        .and_then(|source| dx_testing::rules_dx_version(&source))
        .unwrap_or_else(|error| panic!("{error}"));
    format!("bazel_dep(name = \"rules_dx\", version = \"{version}\")\n")
}

const PROBE: &str = r#"def _impl(_ctx):
    return []

probe = rule(
    implementation = _impl,
    toolchains = [
        config_common.toolchain_type("@bazel_tools//tools/cpp:toolchain_type", mandatory = False),
    ],
)
"#;

const OWN_CC_CONFIG: &str = r#"load("@rules_cc//cc:cc_toolchain_config_lib.bzl", "tool_path")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")

def _impl(ctx):
    return cc_common.create_cc_toolchain_config_info(
        ctx = ctx,
        toolchain_identifier = "own_cc",
        host_system_name = "local",
        target_system_name = "local",
        target_cpu = "own",
        target_libc = "own",
        compiler = "own",
        abi_version = "own",
        abi_libc_version = "own",
        tool_paths = [tool_path(name = name, path = ctx.attr.tool) for name in ["gcc", "ld", "ar", "cpp", "gcov", "nm", "objdump", "strip"]],
    )

own_cc_config = rule(implementation = _impl, attrs = {"tool": attr.string(mandatory = True)})
"#;

/// Writes `own_cc`, the module that registers the consumer's own C++ toolchain.
fn write_own_cc(case: &Case) {
    let tool = format!("own_cc_tool{}", std::env::consts::EXE_SUFFIX);
    case.write(
        "own_cc/MODULE.bazel",
        "module(name = \"own_cc\", version = \"0.0.0\")\nbazel_dep(name = \"rules_cc\", version = \"0.2.28\")\nregister_toolchains(\"//:toolchain\")\n",
    );
    case.write("own_cc/config.bzl", OWN_CC_CONFIG);
    let rel = std::env::var("DX_OWN_CC_TOOL")
        .unwrap_or_else(|_| panic!("DX_OWN_CC_TOOL must name the compiler"));
    let target = case.root().join("own_cc").join(&tool);
    std::fs::copy(resolve_runfiles(&rel), &target)
        .unwrap_or_else(|error| panic!("{}: {error}", target.display()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = case.root().join("own_cc").join(&tool);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    }
    case.write(
        "own_cc/BUILD.bazel",
        &format!(
            r#"load("@rules_cc//cc/toolchains:cc_toolchain.bzl", "cc_toolchain")
load(":config.bzl", "own_cc_config")

own_cc_config(
    name = "config",
    tool = "{tool}",
)

filegroup(
    name = "tools",
    srcs = ["{tool}"],
)

cc_toolchain(
    name = "cc",
    all_files = ":tools",
    ar_files = ":tools",
    as_files = ":tools",
    compiler_files = ":tools",
    dwp_files = ":tools",
    linker_files = ":tools",
    objcopy_files = ":tools",
    strip_files = ":tools",
    toolchain_config = ":config",
)

toolchain(
    name = "toolchain",
    toolchain = ":cc",
    toolchain_type = "@bazel_tools//tools/cpp:toolchain_type",
)
"#
        ),
    );
}

/// Starts a consumer whose only dependency is `mid`, which depends on rules_dx and then on `own_cc`.
fn indirect_consumer(name: &str) -> Case {
    let case = nested::harness_consumer(name);
    let module = dx_testing::read_text(&case.root().join("MODULE.bazel"));
    let dep = dep();
    assert!(module.contains(&dep), "{module}");
    let from_source = nested::compose::rules_dx_from_source("rules_dx");
    assert!(module.contains(&from_source), "{module}");
    let module = module.replace(&from_source, "").replace(
        &dep,
        "bazel_dep(name = \"mid\", version = \"0.0.0\")\nlocal_path_override(module_name = \"mid\", path = \"mid\")\nlocal_path_override(module_name = \"own_cc\", path = \"own_cc\")\n",
    );
    case.write(
        "MODULE.bazel",
        &format!("{module}{}", nested::compose::rules_flutter_override()),
    );
    let rules = resolve_runfiles("MODULE.bazel");
    let rules = std::path::absolute(&rules).unwrap_or_else(|error| panic!("{rules:?}: {error}"));
    let rules = rules.parent().expect("rules_dx runfiles directory");
    case.write("patches/rules_flutter/BUILD.bazel", "");
    for patch in nested::compose::RULES_FLUTTER_PATCHES {
        let rel = format!("patches/rules_flutter/{patch}.patch");
        case.write(&rel, &dx_testing::read_text(&rules.join(&rel)));
    }
    case.write(
        "mid/MODULE.bazel",
        &format!(
            "module(name = \"mid\", version = \"0.0.0\")\n{dep}bazel_dep(name = \"own_cc\", version = \"0.0.0\")\nbazel_dep(name = \"rules_cc\", version = \"0.2.28\")\n"
        ),
    );
    case.write("mid/BUILD.bazel", "");
    case.write(
        "mid/cc.bzl",
        "load(\"@rules_cc//cc:cc_binary.bzl\", _cc_binary = \"cc_binary\")\n\ncc_binary = _cc_binary\n",
    );
    write_own_cc(&case);
    case.write(".bazelrc", "");
    case.write("probe.bzl", PROBE);
    case.write("main.c", "int main(void) { return 0; }\n");
    case.write(
        "BUILD.bazel",
        "load(\"@mid//:cc.bzl\", \"cc_binary\")\nload(\":probe.bzl\", \"probe\")\n\nprobe(name = \"probe\")\n\ncc_binary(\n    name = \"main\",\n    srcs = [\"main.c\"],\n)\n",
    );
    case.use_lock("indirect");
    case
}

/// Turns off the host C++ toolchains of `rules_cc` and `apple_support`.
const NO_DETECT: [&str; 2] = [
    "--repo_env=BAZEL_DO_NOT_DETECT_CPP_TOOLCHAIN=1",
    "--repo_env=BAZEL_NO_APPLE_CPP_TOOLCHAIN=1",
];

/// The `Selected` lines of the C++ toolchain resolution of `//:probe`.
fn selected_cc(case: &Case, flags: &[&str]) -> Vec<String> {
    let mut args = vec![
        "cquery",
        "--color=no",
        "--curses=no",
        "--toolchain_resolution_debug=@bazel_tools//tools/cpp:toolchain_type",
    ];
    args.extend_from_slice(&NO_DETECT);
    args.extend_from_slice(flags);
    args.push("//:probe");
    let run = case.bazel(&args);
    assert!(run.status.success(), "{}", run.combined());
    run.combined()
        .lines()
        .filter(|line| line.contains("Selected") && line.contains("tools/cpp:toolchain_type"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn an_indirect_consumer_builds_with_its_own_cc_toolchain_unless_rules_dx_toolchains_are_on() {
    let case = indirect_consumer("indirect");
    let selected = selected_cc(&case, &[]);
    assert!(
        !selected.is_empty() && selected.iter().all(|line| line.contains("@@own_cc+//:cc")),
        "{selected:?}"
    );
    let enabled = selected_cc(&case, &["--@@rules_dx+//config:toolchains=true"]);
    let rules_dx_cc = if cfg!(target_os = "macos") {
        "@@apple_support+//toolchain:"
    } else {
        "@@llvm+//toolchain:"
    };
    assert!(
        !enabled.is_empty() && enabled.iter().all(|line| line.contains(rules_dx_cc)),
        "{enabled:?}"
    );
    let mut build = vec!["build", "--color=no", "--curses=no"];
    build.extend_from_slice(&NO_DETECT);
    build.push("//:main");
    let run = case.bazel(&build);
    assert!(run.status.success(), "{}", run.combined());
    let mut cquery = vec!["cquery", "--color=no", "--curses=no", "--output=files"];
    cquery.extend_from_slice(&NO_DETECT);
    cquery.push("//:main");
    let files = case.bazel(&cquery);
    assert!(files.status.success(), "{}", files.combined());
    let binary = files
        .stdout
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_else(|| panic!("no output file: {}", files.combined()));
    let text = dx_testing::read_text(&case.root().join(binary));
    assert_eq!(text.trim(), "own_cc", "{binary}");
}

#[test]
fn a_server_restart_refetches_no_repository() {
    if nested::recording() {
        return;
    }
    let (case, _) = locked_consumer("restart");
    let run = case.bazel(nested::HARNESS_QUERY);
    assert!(run.status.success(), "{}", run.combined());
    case.assert_no_refetch(nested::HARNESS_QUERY);
}

#[test]
fn a_changed_repo_env_refetches_the_probe() {
    if nested::recording() {
        return;
    }
    let (case, _) = locked_consumer("probe");
    case.write(
        "probe.bzl",
        r#"def _impl(rctx):
    value = rctx.os.environ.get("DX_REFETCH_PROBE")
    rctx.file("BUILD.bazel", "filegroup(name = \"all\", srcs = [], tags = [\"" + str(value) + "\"])\n")

probe = repository_rule(implementation = _impl, environ = ["DX_REFETCH_PROBE"])
"#,
    );
    case.write("BUILD.bazel", "");
    let module = dx_testing::read_text(&case.root().join("MODULE.bazel"));
    case.write(
        "MODULE.bazel",
        &format!("{module}\nprobe = use_repo_rule(\"//:probe.bzl\", \"probe\")\nprobe(name = \"probe\")\n"),
    );
    let query = |value: &str| {
        vec![
            "query".to_string(),
            "--color=no".to_string(),
            "--curses=no".to_string(),
            format!("--repo_env=DX_REFETCH_PROBE={value}"),
            "@probe//:all".to_string(),
        ]
    };
    let first = query("a");
    let first: Vec<&str> = first.iter().map(String::as_str).collect();
    let run = case.bazel(&first);
    assert!(run.status.success(), "{}", run.combined());
    let second = query("b");
    let second: Vec<&str> = second.iter().map(String::as_str).collect();
    let changed = case.refetched_after_restart(&second, "probe-2.log");
    assert!(
        changed.iter().any(|context| context.contains("probe")),
        "a changed repo env did not refetch the probe: {changed:?}"
    );
    case.assert_no_refetch(&second);
}

#[test]
fn a_consumer_that_loads_an_internal_bzl_fails() {
    if nested::recording() {
        return;
    }
    let (case, _) = locked_consumer("internal_load");
    case.write(
        "BUILD.bazel",
        "load(\"@rules_dx//core/quality:taxonomy.bzl\", \"TAXONOMY\")\n\nfilegroup(name = \"all\", tags = [str(len(TAXONOMY))])\n",
    );
    case.build_fails_with("//:all", &["is not visible for loading"]);
}

#[test]
fn a_root_only_tag_in_a_dependency_warns_and_is_ignored() {
    // Its lock adds `mid` to the harness lock, so the plain harness consumer records the set.
    if nested::recording() {
        return;
    }
    let case = nested::harness_consumer("root_only");
    let dep = dep();
    let module = dx_testing::read_text(&case.root().join("MODULE.bazel"));
    case.write(
        "MODULE.bazel",
        &format!(
            "{module}bazel_dep(name = \"mid\", version = \"0.0.0\")\nlocal_path_override(module_name = \"mid\", path = \"mid\")\n"
        ),
    );
    // The version is not pinned, so the run fails if the extension reads the tag.
    case.write(
        "mid/MODULE.bazel",
        &format!(
            "module(name = \"mid\", version = \"0.0.0\")\n{dep}python = use_extension(\"@rules_dx//python:extensions.bzl\", \"python\")\npython.toolchain(python_version = \"0.0\")\n"
        ),
    );
    case.write("mid/BUILD.bazel", "");
    case.use_lock("harness");
    // The hub repo comes from the python extension alone, so the query runs no other extension.
    let run = case.bazel(&[
        "query",
        "--color=no",
        "--curses=no",
        "@@rules_dx++python+dx_python_toolchains//:all",
    ]);
    assert!(run.status.success(), "{}", run.combined());
    let warning = "WARNING: python: module 'mid' sets python.toolchain(...), which is ignored because only the root module's toolchain tags count";
    assert_eq!(
        run.combined().matches(warning).count(),
        1,
        "{}",
        run.combined()
    );
}

#[test]
fn a_bare_consumer_resolves_every_registered_toolchain() {
    let case = nested::harness_consumer("bare");
    let module = dx_testing::read_text(&case.root().join("MODULE.bazel"));
    let module = module.replace(&nested::compose::rules_dx_from_source("rules_dx"), "");
    assert!(
        !module.contains("rules_rust") && !module.contains("use_extension"),
        "{module}"
    );
    case.write("MODULE.bazel", &module);
    case.write("probe.bzl", PROBE);
    case.write(
        "BUILD.bazel",
        "load(\":probe.bzl\", \"probe\")\n\nprobe(name = \"probe\")\n",
    );
    case.use_lock("indirect");
    let run = case.bazel(&["build", "--color=no", "--curses=no", "//:probe"]);
    assert!(run.status.success(), "{}", run.combined());
}

/// A language whose toolchains are generated into `toolchains/<lang>` and resolved lazily.
struct Migrated {
    lang: String,
    hub: String,
    per_platform: bool,
    platforms: Vec<String>,
    /// Some platforms take their toolchain from the upstream `rules_<lang>` module, which its own registration fetches.
    upstream_toolchains: bool,
}

impl Migrated {
    /// Whether the repository named by `canonical` belongs to this language.
    fn owns(&self, canonical: &str) -> bool {
        let name = canonical
            .rsplit('+')
            .find(|part| !part.is_empty())
            .unwrap_or(canonical);
        name == self.hub
            || (self.per_platform && name.starts_with(&self.hub))
            || (!self.upstream_toolchains && name == format!("rules_{}", self.lang))
            || name == self.lang
            || name.starts_with(&format!("{}_", self.lang))
    }
}

fn rules_dx_root() -> std::path::PathBuf {
    let module =
        std::path::absolute(resolve_runfiles("MODULE.bazel")).expect("absolute MODULE.bazel");
    module.parent().expect("rules_dx root").to_path_buf()
}

/// Every `toolchains/<lang>` package, with the repositories its `lang.json` `toolchains` block names.
fn migrated() -> Vec<Migrated> {
    let root = rules_dx_root();
    let mut found = Vec::new();
    for entry in std::fs::read_dir(root.join("toolchains")).expect("read toolchains") {
        let entry = entry.expect("toolchains entry");
        if !entry.file_type().expect("file type").is_dir() {
            continue;
        }
        let lang = entry.file_name().to_string_lossy().into_owned();
        let manifest: serde_json::Value =
            serde_json::from_str(&dx_testing::read_text(&root.join(&lang).join("lang.json")))
                .unwrap_or_else(|error| panic!("{lang}/lang.json: {error}"));
        let block = &manifest["toolchains"];
        let target = block["target"]
            .as_str()
            .unwrap_or_else(|| panic!("{lang}/lang.json has no toolchains.target"));
        let hub = target
            .strip_prefix('@')
            .and_then(|rest| rest.split("//").next())
            .unwrap_or_else(|| panic!("{lang}: toolchains.target {target} names no repository"));
        // A target inside rules_dx names no repository of its own.
        let hub = if hub == "rules_dx" { "" } else { hub };
        let platforms = block["platforms"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|platform| platform.as_str().expect("platform name").to_owned())
            .collect();
        let upstream_toolchains = block["external"]
            .as_array()
            .is_some_and(|external| !external.is_empty());
        found.push(Migrated {
            lang,
            upstream_toolchains,
            per_platform: hub.contains("{platform}"),
            hub: hub.split("{platform}").next().unwrap_or(hub).to_owned(),
            platforms,
        });
    }
    assert!(!found.is_empty(), "no toolchains/<lang> package");
    found.sort_by(|a, b| a.lang.cmp(&b.lang));
    found
}

/// The canonical names of the repositories `bazel args` fetches in `case`.
fn fetched(case: &Case, args: &[&str]) -> Vec<String> {
    let mut fetches = nested::record::Fetches::default();
    let run = case.bazel_logged(case.root(), args, &mut fetches);
    assert!(run.status.success(), "{}", run.combined());
    fetches.ran.into_iter().collect()
}

const FETCH_GUARD_BUILD: [&str; 5] = ["build", "--nobuild", "--color=no", "--curses=no", "//..."];

/// Starts a rules_dx consumer with no toolchain tags and the BUILD file `build`.
fn guard_consumer(name: &str, stem: &str, build: &str) -> Case {
    let case = nested::harness_consumer(name);
    let module = dx_testing::read_text(&case.root().join("MODULE.bazel"));
    case.write(
        "MODULE.bazel",
        &module.replace(&nested::compose::rules_dx_from_source("rules_dx"), ""),
    );
    case.write("BUILD.bazel", build);
    case.write("lib.cc", "");
    case.write("lib.rb", "");
    case.use_lock(stem);
    case
}

/// The patched modules the bare consumers of the harness override, as `dx generate` does.
const PATCHED_ROOTS: [&str; 7] = [
    "protobuf",
    "rules_cc",
    "rules_java",
    "apple_support",
    "rules_apple",
    "rules_dart",
    "rules_flutter",
];

/// A bare consumer with the patched-module overrides, plus the version pins of `dx generate` when `pins`.
fn pinned_consumer(name: &str, pins: bool) -> Case {
    let case = guard_consumer(
        name,
        "bare_cc",
        "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\n\ncc_library(\n    name = \"lib\",\n    srcs = [\"lib.cc\"],\n)\n",
    );
    let mut module = dx_testing::read_text(&case.root().join("MODULE.bazel"));
    for patched in PATCHED_ROOTS {
        module.push_str(
            &nested::compose::write_root_patch_override(
                case.root(),
                &rules_dx_root(),
                patched,
                &[],
            )
            .unwrap_or_else(|error| panic!("{error}")),
        );
    }
    if pins {
        let table = dx_testing::read_text(&rules_dx_root().join("cli/adopt/src/module_pins.txt"));
        for (name, version) in table.lines().filter_map(|line| line.split_once(' ')) {
            module.push_str(&format!(
                "single_version_override(module_name = \"{name}\", version = \"{version}\")\n"
            ));
        }
    }
    case.write("MODULE.bazel", &module);
    case
}

/// What Bazel read to resolve the modules of a consumer.
struct Resolution {
    /// The module files it fetched, as `module@version`.
    module_files: Vec<String>,
    /// The `source.json` of each selected module, which is read once per selected version.
    selected: Vec<String>,
}

/// Resolves in a server that has fetched nothing yet, so every read shows in the profile.
fn resolve(case: &Case) -> Resolution {
    let profile = case.root().join("resolve.profile.json");
    let flag = format!("--profile={}", dx_testing::path_text(&profile));
    let mut args: Vec<&str> = FETCH_GUARD_BUILD.to_vec();
    args.push(&flag);
    let run = case.bazel(&args);
    assert!(run.status.success(), "{}", run.combined());
    let profile: serde_json::Value =
        serde_json::from_str(&dx_testing::read_text(&profile)).expect("profile JSON");
    let names: Vec<&str> = profile["traceEvents"]
        .as_array()
        .expect("traceEvents")
        .iter()
        .filter_map(|event| event["name"].as_str())
        .collect();
    let collect = |prefix: &str, suffix: &str| {
        let mut found: Vec<String> = names
            .iter()
            .filter_map(|name| name.strip_prefix(prefix))
            .filter(|rest| rest.ends_with(suffix))
            .map(str::to_owned)
            .collect();
        found.sort();
        found.dedup();
        found
    };
    Resolution {
        module_files: collect("fetch module file: ", ""),
        selected: collect("download file: ", "/source.json"),
    }
}

#[test]
fn pinning_the_deep_modules_cuts_the_module_files_read_and_selects_the_same_versions() {
    let plain = pinned_consumer("module_pins_off", false);
    let before = resolve(&plain);
    let stopped = plain.bazel(&["shutdown"]);
    assert!(stopped.status.success(), "{}", stopped.combined());
    let after = resolve(&pinned_consumer("module_pins_on", true));
    if nested::recording() {
        return;
    }
    let (read_before, read_after) = (before.module_files.len(), after.module_files.len());
    assert!(
        read_after * 2 <= read_before,
        "{read_after} module files with pins, {read_before} without"
    );
    assert!(before.selected.len() > 20, "{:?}", before.selected);
    assert_eq!(
        before.selected, after.selected,
        "the pins changed which module versions Bazel selects"
    );
}

#[test]
fn a_bare_consumer_fetches_no_repository_of_a_migrated_language() {
    let case = guard_consumer(
        "fetch_guard_bare",
        "bare_cc",
        "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\n\ncc_library(\n    name = \"lib\",\n    srcs = [\"lib.cc\"],\n)\n",
    );
    let mut module = dx_testing::read_text(&case.root().join("MODULE.bazel"));
    for pinned in PATCHED_ROOTS {
        module.push_str(
            &nested::compose::write_root_patch_override(case.root(), &rules_dx_root(), pinned, &[])
                .unwrap_or_else(|error| panic!("{error}")),
        );
    }
    case.write("MODULE.bazel", &module);
    let ran = fetched(&case, &FETCH_GUARD_BUILD);
    if nested::recording() {
        return;
    }
    assert!(ran.iter().any(|repo| repo == "rules_dx+"), "{ran:?}");
    let protobuf: Vec<&String> = ran
        .iter()
        .filter(|repo| repo.starts_with("protobuf+"))
        .collect();
    assert!(
        protobuf.is_empty(),
        "a consumer that uses no proto fetched protobuf: {protobuf:?}"
    );
    for (module, used) in [
        ("rules_apple+", "Apple"),
        ("rules_dart+", "Dart"),
        ("rules_flutter+", "Flutter"),
    ] {
        let fetched_repos: Vec<&String> =
            ran.iter().filter(|repo| repo.starts_with(module)).collect();
        assert!(
            fetched_repos.is_empty(),
            "a consumer that uses no {used} fetched {module}: {fetched_repos:?}"
        );
    }
    for language in migrated() {
        let owned: Vec<&String> = ran.iter().filter(|repo| language.owns(repo)).collect();
        assert!(
            owned.is_empty(),
            "a consumer that uses no {} fetched its repositories: {owned:?}",
            language.lang
        );
    }
}

/// A rule that needs the Dart toolchain rules_dx registers.
const DART_PROBE: &str = r#"def _impl(_ctx):
    return []

probe = rule(
    implementation = _impl,
    toolchains = ["@rules_dx//dart/private/toolchain:toolchain_type"],
)
"#;

#[test]
fn a_changed_default_dart_sdk_without_the_hub_registered_fails_naming_it() {
    let case = guard_consumer(
        "default_dart_sdk",
        "dart_default_sdk",
        "load(\":probe.bzl\", \"probe\")\n\nprobe(name = \"probe\")\n",
    );
    case.write("probe.bzl", DART_PROBE);
    let mut module = dx_testing::read_text(&case.root().join("MODULE.bazel"));
    module.push_str(
        &nested::compose::write_root_patch_override(
            case.root(),
            &rules_dx_root(),
            "rules_dart",
            &[],
        )
        .unwrap_or_else(|error| panic!("{error}")),
    );
    module.push_str(
        "bazel_dep(name = \"rules_dart\", version = \"0.10.0\")\ndart = use_extension(\"@rules_dart//dart:extensions.bzl\", \"dart\")\ndart.toolchain(name = \"alt\", dart_version = \"3.14.1\")\ndart.use_sdk(name = \"alt\")\n",
    );
    case.write("MODULE.bazel", &module);
    let run = case.bazel(&["build", "--color=no", "--curses=no", "//:probe"]);
    if nested::recording() {
        return;
    }
    assert!(!run.status.success(), "{}", run.combined());
    let output = run.combined();
    for fragment in [
        "chooses the Dart SDK \"alt\"",
        "register_toolchains(\"@dart_toolchains//:all\"",
    ] {
        assert!(output.contains(fragment), "missing {fragment}: {output}");
    }
}

#[test]
fn a_consumer_of_one_migrated_language_fetches_only_its_toolchain_repositories() {
    let case = guard_consumer(
        "fetch_guard_ruby",
        "ruby_only",
        "load(\"@rules_dx//ruby:defs.bzl\", \"ruby_binary\")\n\nruby_binary(\n    name = \"bin\",\n    srcs = [\"lib.rb\"],\n    main = \"lib.rb\",\n)\n",
    );
    let ran = fetched(&case, &FETCH_GUARD_BUILD);
    if nested::recording() {
        return;
    }
    let languages = migrated();
    let used = languages
        .iter()
        .find(|language| language.lang == "ruby")
        .expect("toolchains/ruby");
    assert!(
        ran.iter()
            .any(|repo| repo.ends_with(&format!("+{}", used.hub))),
        "the ruby consumer did not fetch {}: {ran:?}",
        used.hub
    );
    for other in languages
        .iter()
        .filter(|language| language.lang != used.lang)
    {
        let owned: Vec<&String> = ran.iter().filter(|repo| other.owns(repo)).collect();
        assert!(
            owned.is_empty(),
            "a {} consumer fetched {} repositories: {owned:?}",
            used.lang,
            other.lang
        );
    }
    let host = host_platform();
    for platform in used.platforms.iter().filter(|platform| **platform != host) {
        let tags = platform_tags(platform);
        let foreign: Vec<&String> = ran
            .iter()
            .filter(|repo| used.owns(repo) && tags.iter().any(|tag| repo.contains(tag.as_str())))
            .collect();
        assert!(
            foreign.is_empty(),
            "a {} consumer on {host} fetched repositories for {platform}: {foreign:?}",
            used.lang
        );
    }
}

/// The `<os>_<cpu>` name `platforms.json` gives the host.
fn host_platform() -> String {
    let os = std::env::consts::OS;
    let cpu = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    };
    format!("{os}_{cpu}")
}

/// The repository-name spellings of a platform: `<os>_<cpu>` and `<cpu>_<os>`, with `darwin` for macOS.
fn platform_tags(platform: &str) -> Vec<String> {
    let (os, cpu) = platform.split_once('_').expect("platform is <os>_<cpu>");
    let mut tags = Vec::new();
    for os in [os, if os == "macos" { "darwin" } else { os }] {
        for cpu in [cpu, if cpu == "arm64" { "aarch64" } else { cpu }] {
            tags.push(format!("{os}_{cpu}"));
            tags.push(format!("{cpu}_{os}"));
        }
    }
    tags.sort();
    tags.dedup();
    tags
}

#[test]
fn a_consumer_without_the_rules_rust_override_loads_the_rust_rules() {
    let case = nested::harness_consumer("stock_rules_rust");
    let module = dx_testing::read_text(&case.root().join("MODULE.bazel"));
    let module = module.replace(&nested::compose::rules_dx_from_source("rules_dx"), "");
    assert!(!module.contains("rules_rust"), "{module}");
    case.write("MODULE.bazel", &module);
    case.write(
        "BUILD.bazel",
        "load(\"@rules_dx//rust:defs.bzl\", \"rust_library\")\n\nrust_library(\n    name = \"lib\",\n    srcs = [\"lib.rs\"],\n)\n",
    );
    case.write("lib.rs", "");
    case.use_lock("stock_rules_rust");
    let run = case.bazel(&["query", "--color=no", "--curses=no", "//:lib"]);
    assert!(run.status.success(), "{}", run.combined());
}

#[test]
fn a_download_outside_the_cache_sets_fails_with_its_url() {
    if nested::recording() {
        return;
    }
    let (case, _) = locked_consumer("undeclared");
    let rules_py = "4e50948fbb8564a8b3a3b1f354cd9ec7ffdfe304f63c6a5feb1fdbcfbfc782bd";
    let config = nested::Config::from_env().unwrap_or_else(|error| panic!("config: {error}"));
    let declared: Vec<_> = config
        .cache
        .into_iter()
        .filter(|download| download.digest != rules_py)
        .collect();
    let private = tmpdir().join("undeclared-cache");
    nested::cache::install(&private, &declared).expect("install the private cache");
    let cache_flag = format!("--repository_cache={}", private.display());
    let mut query = nested::HARNESS_QUERY.to_vec();
    query.insert(1, "--repo_contents_cache=");
    query.insert(1, &cache_flag);
    let message =
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case.bazel(&query))) {
            Ok(run) => panic!("no panic: {}", run.combined()),
            Err(panic) => panic.downcast_ref::<String>().cloned().unwrap_or_default(),
        };
    assert!(
        message.contains("https://github.com/aspect-build/rules_py/releases/download/v2.0.0-alpha.11/rules_py-v2.0.0-alpha.11.tar.gz"),
        "{message}"
    );
    assert!(message.contains("nested_repository_cache"), "{message}");
}

#[cfg(target_os = "linux")]
#[test]
fn nested_commands_see_no_host_path_and_a_home_under_the_test_tmpdir() {
    let tmpdir = std::path::PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("TEST_TMPDIR"));
    let case = nested::case("environment");
    std::fs::write(
        case.join("MODULE.bazel"),
        "module(name = \"environment\")\n",
    )
    .unwrap_or_else(|error| panic!("write MODULE.bazel: {error}"));
    let run = case.bazel(&["info", "output_base"]);
    assert!(run.status.success(), "{}", run.combined());
    let output_base = std::path::PathBuf::from(run.stdout.trim());
    assert!(
        output_base.starts_with(&tmpdir),
        "{}",
        output_base.display()
    );
    assert!(
        case.root().starts_with(&tmpdir),
        "{}",
        case.root().display()
    );
    let environ = std::fs::read(format!("/proc/{}/environ", case.servers()[0])).expect("environ");
    let environ = String::from_utf8_lossy(&environ);
    let vars: Vec<&str> = environ.split('\0').collect();
    let bin = case.wrapper();
    let path = format!("PATH={}:/dx_no_path", bin.parent().expect("bin").display());
    assert!(vars.contains(&path.as_str()), "{vars:?}");
    let home = vars
        .iter()
        .find_map(|var| var.strip_prefix("HOME="))
        .expect("HOME");
    assert!(std::path::Path::new(home).starts_with(&tmpdir), "{home}");
}

#[test]
fn nested_bazel_runs_the_pinned_binary_without_bazelisk() {
    let key = std::env::var(nested::PINNED_ENV)
        .unwrap_or_else(|_| panic!("{} must name the pinned binary", nested::PINNED_ENV));
    let pinned = std::path::absolute(rlocation(&key).expect("pinned runfile"))
        .expect("absolute pinned path");
    let config = nested::Config::from_env().unwrap_or_else(|error| panic!("config: {error}"));
    assert_eq!(config.bazel, pinned);
    assert!(config.bazel.is_absolute(), "{}", config.bazel.display());
    let version = read_runfiles(".bazelversion");
    let case = nested::case("pinned");
    std::fs::write(case.join("MODULE.bazel"), "module(name = \"pinned\")\n")
        .unwrap_or_else(|error| panic!("write MODULE.bazel: {error}"));
    let run = case.bazel(&["version"]);
    assert!(run.status.success(), "{}", run.combined());
    let label = format!("Build label: {}", version.trim());
    assert!(
        run.stdout.lines().any(|line| line.trim() == label),
        "{}",
        run.combined()
    );
}

fn tmpdir() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("TEST_TMPDIR"))
}

fn probe(shared: &str) -> dx_testing::Run {
    let rel = std::env::var("DX_NESTED_PROBE")
        .unwrap_or_else(|_| panic!("DX_NESTED_PROBE must name the probe"));
    let version = read_runfiles(".bazelversion");
    let probe_tmp = dx_test_scratch::scratch("probe").unwrap().keep();
    let probe = run(
        &resolve_runfiles(&rel),
        &[],
        &[
            ("DX_PROBE_BAZEL_VERSION", version.trim()),
            ("TEST_TMPDIR", &probe_tmp.to_string_lossy()),
            (nested::SHARED_ENV, shared),
            (nested::CACHES_ENV, ""),
            (nested::SHARED_LIMIT_ENV, ""),
            ("DX_NESTED_BAZEL_NETWORK", ""),
        ],
    )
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

#[test]
fn a_shared_root_extracts_the_install_base_once_and_reuses_a_repository() {
    let shared = tmpdir().join("shared");
    let shared = shared.to_string_lossy();
    let first = probe(&shared);
    assert_eq!(
        probe_line(&first, "extracted"),
        "true",
        "{}",
        first.combined()
    );
    assert!(
        probe_line(&first, "fetched").contains("dx_probe"),
        "{}",
        first.combined()
    );
    let second = probe(&shared);
    assert_eq!(
        probe_line(&second, "extracted"),
        "false",
        "{}",
        second.combined()
    );
    assert_eq!(probe_line(&second, "fetched"), "", "{}", second.combined());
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
    if let Err(error) = dx_test_wait::pid_gone(pid, Duration::from_secs(3)) {
        panic!("nested Bazel server {pid} outlived its test binary: {error}");
    }
}
