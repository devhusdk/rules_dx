use std::path::{Path, PathBuf};

use std::collections::BTreeMap;

use dx_nested::compose::{
    built_tool_assets, local_rules_dx, module_body, rules_flutter_override, rules_py_override,
    write_root_patch_override, write_root_patch_overrides, write_rules_py_patches,
};
use dx_nested::{Case, compose, consumer_module, harness_consumer};

type Env = Vec<(&'static str, String)>;

/// One nested Bazel command a fixture's tests run, and whether it exits 0.
pub struct Step {
    pub args: Vec<String>,
    pub succeeds: bool,
}

fn step(args: &[&str], succeeds: bool) -> Step {
    Step {
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        succeeds,
    }
}

/// A consumer workspace the nested tests stage, the checked-in lock its tests share, the cache set
/// they read offline, and the commands they run, which decide what the lock holds.
pub struct Fixture {
    pub name: &'static str,
    pub lock: &'static str,
    pub set: &'static str,
    /// The `std::env::consts::OS` the tests run on, or `None` for every host.
    pub os: Option<&'static str>,
    stage: fn() -> Result<Case, String>,
    env: fn() -> Result<Env, String>,
    steps: fn() -> Result<Vec<Step>, String>,
}

impl Fixture {
    /// # Errors
    ///
    /// Returns `Err` when a staged input is missing.
    pub fn stage(&self) -> Result<Case, String> {
        (self.stage)()
    }

    /// Stages the fixture with its checked-in lock, which only `consumer_locks` records.
    ///
    /// # Errors
    ///
    /// Returns `Err` when a staged input is missing.
    pub fn locked(&self) -> Result<Case, String> {
        let case = self.stage()?;
        case.use_fixture_lock(self.lock);
        Ok(case)
    }

    /// # Errors
    ///
    /// Returns `Err` when an input the environment names is missing.
    pub fn env(&self) -> Result<Env, String> {
        (self.env)()
    }

    /// # Errors
    ///
    /// Returns `Err` when an input the commands name is missing.
    pub fn steps(&self) -> Result<Vec<Step>, String> {
        (self.steps)()
    }

    #[must_use]
    pub fn runs_here(&self) -> bool {
        self.os.is_none_or(|os| os == std::env::consts::OS)
    }
}

fn no_env() -> Result<Env, String> {
    Ok(Env::new())
}

pub const FIXTURES: &[Fixture] = &[
    Fixture {
        name: "apple",
        lock: "apple",
        set: "apple",
        os: Some("macos"),
        stage: apple,
        env: no_env,
        steps: || Ok(vec![step(&apple_build(), true)]),
    },
    Fixture {
        name: "bare",
        lock: "indirect",
        set: "harness",
        os: None,
        stage: bare,
        env: no_env,
        steps: || Ok(vec![step(PROBE_BUILD, true)]),
    },
    Fixture {
        name: "bare_cc",
        lock: "bare_cc",
        set: "harness",
        os: None,
        stage: bare_cc,
        env: no_env,
        steps: || Ok(vec![step(FETCH_GUARD_BUILD, true)]),
    },
    Fixture {
        name: "bare_cc_msvc",
        lock: "bare_cc",
        set: "harness",
        os: None,
        stage: bare_cc_msvc,
        env: no_env,
        steps: || {
            Ok(vec![
                step(MSVC_PROBE_BUILD, true),
                step(MSVC_APP_BUILD, false),
            ])
        },
    },
    Fixture {
        name: "cpp_rust",
        lock: "cpp_rust",
        set: "cpp_rust",
        os: None,
        stage: || hermetic("cpp_rust"),
        env: hermetic_env,
        steps: || Ok(hermetic_commands(&hermetic_manifest()?).steps()),
    },
    Fixture {
        name: "dart_default_sdk",
        lock: "dart_default_sdk",
        set: "harness",
        os: None,
        stage: dart_default_sdk,
        env: no_env,
        steps: || Ok(vec![step(PROBE_BUILD, false)]),
    },
    Fixture {
        name: "harness",
        lock: "harness",
        set: "harness",
        os: None,
        stage: harness,
        env: no_env,
        steps: || Ok(vec![step(dx_nested::HARNESS_QUERY, true)]),
    },
    Fixture {
        name: "indirect",
        lock: "indirect",
        set: "harness",
        os: None,
        stage: indirect,
        env: no_env,
        steps: || {
            Ok([
                selected_cc(&[]),
                selected_cc(&[TOOLCHAINS_ON]),
                indirect_build(),
                indirect_files(),
            ]
            .into_iter()
            .map(|args| Step {
                args,
                succeeds: true,
            })
            .collect())
        },
    },
    Fixture {
        name: "ruby_only",
        lock: "ruby_only",
        set: "harness",
        os: None,
        stage: ruby_only,
        env: no_env,
        steps: || Ok(vec![step(FETCH_GUARD_BUILD, true)]),
    },
    Fixture {
        name: "stock_rules_rust",
        lock: "stock_rules_rust",
        set: "harness",
        os: None,
        stage: stock_rules_rust,
        env: no_env,
        steps: || Ok(vec![step(STOCK_QUERY, true)]),
    },
];

/// # Errors
///
/// Returns `Err` when no fixture is called `name`.
pub fn find(name: &str) -> Result<&'static Fixture, String> {
    FIXTURES
        .iter()
        .find(|fixture| fixture.name == name)
        .ok_or_else(|| format!("no consumer fixture is called {name}"))
}

/// Stages the fixture `name` with its checked-in lock.
///
/// # Panics
///
/// Panics when the fixture is unknown or cannot be staged.
#[must_use]
#[track_caller]
#[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
pub fn locked(name: &str) -> Case {
    find(name)
        .and_then(Fixture::locked)
        .unwrap_or_else(|error| panic!("fixture {name}: {error}"))
}

pub const PROBE_BUILD: &[&str] = &["build", "--color=no", "--curses=no", "//:probe"];

pub const FETCH_GUARD_BUILD: &[&str] =
    &["build", "--nobuild", "--color=no", "--curses=no", "//..."];

pub const STOCK_QUERY: &[&str] = &["query", "--color=no", "--curses=no", "//:lib"];

pub const WINDOWS_PLATFORM: &str = "--platforms=@rules_dx//tools/platforms:windows_x86_64";

pub const MSVC_PROBE_BUILD: &[&str] = &[
    "build",
    "--nobuild",
    "--color=no",
    "--curses=no",
    WINDOWS_PLATFORM,
    "//:probe",
];

pub const MSVC_APP_BUILD: &[&str] = &[
    "build",
    "--color=no",
    "--curses=no",
    WINDOWS_PLATFORM,
    "//:app",
];

/// Turns off the host C++ toolchains of `rules_cc` and `apple_support`.
pub const NO_DETECT: [&str; 2] = [
    "--repo_env=BAZEL_DO_NOT_DETECT_CPP_TOOLCHAIN=1",
    "--repo_env=BAZEL_NO_APPLE_CPP_TOOLCHAIN=1",
];

pub const TOOLCHAINS_ON: &str = "--@@rules_dx+//config:toolchains=true";

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

/// The cquery that prints the C++ toolchain resolution of `//:probe` under `flags`.
#[must_use]
pub fn selected_cc(flags: &[&str]) -> Vec<String> {
    let mut args = owned(&[
        "cquery",
        "--color=no",
        "--curses=no",
        "--toolchain_resolution_debug=@bazel_tools//tools/cpp:toolchain_type",
    ]);
    args.extend(owned(&NO_DETECT));
    args.extend(owned(flags));
    args.push("//:probe".to_owned());
    args
}

#[must_use]
pub fn indirect_build() -> Vec<String> {
    let mut args = owned(&["build", "--color=no", "--curses=no"]);
    args.extend(owned(&NO_DETECT));
    args.push("//:main".to_owned());
    args
}

#[must_use]
pub fn indirect_files() -> Vec<String> {
    let mut args = owned(&["cquery", "--color=no", "--curses=no", "--output=files"]);
    args.extend(owned(&NO_DETECT));
    args.push("//:main".to_owned());
    args
}

/// The apps the apple consumer builds: the Mac app only on an Apple silicon host.
#[must_use]
pub fn apple_build() -> Vec<&'static str> {
    let mut args = vec![
        "build",
        "--color=no",
        "--curses=no",
        "//phone:phone_app",
        "//share",
    ];
    if cfg!(target_arch = "aarch64") {
        args.push("//desk:desk_app");
    }
    args
}

pub const PROBE: &str = r#"def _impl(_ctx):
    return []

probe = rule(
    implementation = _impl,
    toolchains = [
        config_common.toolchain_type("@bazel_tools//tools/cpp:toolchain_type", mandatory = False),
    ],
)
"#;

const OPTIONAL_CC_PROBE: &str = r#"_CC = "@bazel_tools//tools/cpp:toolchain_type"

def _impl(ctx):
    if ctx.toolchains[_CC] == None:
        fail("no C++ toolchain resolved")
    return []

probe = rule(
    implementation = _impl,
    toolchains = [config_common.toolchain_type(_CC, mandatory = False)],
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

const OWN_CC_TOOL_ENV: &str = "DX_OWN_CC_TOOL";

const BARE_CC_BUILD: &str = "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\n\ncc_library(\n    name = \"lib\",\n    srcs = [\"lib.cc\"],\n)\n";

const MSVC_BUILD: &str = "load(\":probe.bzl\", \"probe\")\nload(\"@rules_dx//cc:defs.bzl\", \"cc_binary\")\n\nprobe(name = \"probe\")\n\ncc_binary(\n    name = \"app\",\n    srcs = [\"lib.cc\"],\n    tags = [\"manual\"],\n)\n";

const RUBY_BUILD: &str = "load(\"@rules_dx//ruby:defs.bzl\", \"ruby_binary\")\n\nruby_binary(\n    name = \"bin\",\n    srcs = [\"lib.rb\"],\n    main = \"lib.rb\",\n)\n";

const PROBE_TARGET: &str = "load(\":probe.bzl\", \"probe\")\n\nprobe(name = \"probe\")\n";

const DART_PROBE: &str = r#"def _impl(_ctx):
    return []

probe = rule(
    implementation = _impl,
    toolchains = ["@rules_dx//dart/private/toolchain:toolchain_type"],
)
"#;

const PINNED_BY_BARE_CC: [&str; 7] = [
    "protobuf",
    "rules_cc",
    "rules_java",
    "apple_support",
    "rules_apple",
    "rules_dart",
    "rules_flutter",
];

/// # Errors
///
/// Returns `Err` when `MODULE.bazel` is not in the runfiles.
pub fn rules_dx_root() -> Result<PathBuf, String> {
    let module = dx_testing::resolve_runfiles("MODULE.bazel");
    let module =
        std::path::absolute(&module).map_err(|error| format!("{}: {error}", module.display()))?;
    module
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("no directory above {}", module.display()))
}

/// # Errors
///
/// Returns `Err` when the checkout or its version is missing.
pub fn rules_dx_dep() -> Result<String, String> {
    let version = dx_testing::rules_dx_version(&dx_testing::rules_dx_source()?)?;
    Ok(format!(
        "bazel_dep(name = \"rules_dx\", version = \"{version}\")\n"
    ))
}

fn harness() -> Result<Case, String> {
    let case = harness_consumer("harness");
    case.write("BUILD.bazel", "");
    Ok(case)
}

/// Writes a module with `deps` and `extra` but no prebuilt built from source.
fn without_prebuilts(case: &Case, deps: &str, extra: &str) -> Result<(), String> {
    case.write(
        "MODULE.bazel",
        &format!(
            "module(name = \"consumer\")\n\n{deps}{}{}{extra}",
            local_rules_dx(&rules_dx_root()?),
            rules_py_override(),
        ),
    );
    Ok(())
}

fn stock_rules_rust() -> Result<Case, String> {
    let case = harness_consumer("stock_rules_rust");
    without_prebuilts(&case, &rules_dx_dep()?, "")?;
    case.write(
        "BUILD.bazel",
        "load(\"@rules_dx//rust:defs.bzl\", \"rust_library\")\n\nrust_library(\n    name = \"lib\",\n    srcs = [\"lib.rs\"],\n)\n",
    );
    case.write("lib.rs", "");
    Ok(case)
}

fn bare() -> Result<Case, String> {
    let case = harness_consumer("bare");
    without_prebuilts(&case, &rules_dx_dep()?, "")?;
    case.write("probe.bzl", PROBE);
    case.write("BUILD.bazel", PROBE_TARGET);
    Ok(case)
}

fn guard(name: &str, build: &str) -> Result<Case, String> {
    let case = harness_consumer(name);
    without_prebuilts(&case, &rules_dx_dep()?, "")?;
    case.write("BUILD.bazel", build);
    case.write("lib.cc", "");
    case.write("lib.rb", "");
    Ok(case)
}

/// Writes the root's patch overrides of `modules` into `case` and returns their module lines.
fn root_overrides(case: &Case, modules: &[&str]) -> Result<String, String> {
    let rules = rules_dx_root()?;
    let mut overrides = String::new();
    for module in modules {
        overrides.push_str(&write_root_patch_override(
            case.root(),
            &rules,
            module,
            &[],
        )?);
    }
    Ok(overrides)
}

fn bare_cc_with(name: &str, build: &str) -> Result<Case, String> {
    let case = guard(name, build)?;
    let overrides = root_overrides(&case, &PINNED_BY_BARE_CC)?;
    without_prebuilts(&case, &rules_dx_dep()?, &overrides)?;
    Ok(case)
}

fn bare_cc() -> Result<Case, String> {
    bare_cc_with("bare_cc", BARE_CC_BUILD)
}

fn bare_cc_msvc() -> Result<Case, String> {
    let case = bare_cc_with("bare_cc_msvc", MSVC_BUILD)?;
    case.write("probe.bzl", OPTIONAL_CC_PROBE);
    case.write("lib.cc", "int main() { return 0; }\n");
    Ok(case)
}

fn ruby_only() -> Result<Case, String> {
    guard("ruby_only", RUBY_BUILD)
}

fn dart_default_sdk() -> Result<Case, String> {
    let case = guard("dart_default_sdk", PROBE_TARGET)?;
    case.write("probe.bzl", DART_PROBE);
    let overrides = root_overrides(&case, &["rules_dart"])?;
    without_prebuilts(
        &case,
        &rules_dx_dep()?,
        &format!(
            "{overrides}bazel_dep(name = \"rules_dart\", version = \"{}\")\ndart = use_extension(\"@rules_dart//dart:extensions.bzl\", \"dart\")\ndart.toolchain(name = \"alt\", dart_version = \"3.14.1\")\ndart.use_sdk(name = \"alt\")\n",
            dx_versions::RULES_DART_VERSION,
        ),
    )?;
    Ok(case)
}

fn write_own_cc(case: &Case) -> Result<(), String> {
    let tool = format!("own_cc_tool{}", std::env::consts::EXE_SUFFIX);
    case.write(
        "own_cc/MODULE.bazel",
        &format!(
            "module(name = \"own_cc\", version = \"0.0.0\")\nbazel_dep(name = \"rules_cc\", version = \"{}\")\nregister_toolchains(\"//:toolchain\")\n",
            dx_versions::RULES_CC_VERSION,
        ),
    );
    case.write("own_cc/config.bzl", OWN_CC_CONFIG);
    let rel = std::env::var(OWN_CC_TOOL_ENV)
        .map_err(|error| format!("{OWN_CC_TOOL_ENV}: {error}; it must name the compiler"))?;
    let target = case.root().join("own_cc").join(&tool);
    std::fs::copy(dx_testing::resolve_runfiles(&rel), &target)
        .map_err(|error| format!("{}: {error}", target.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))
            .map_err(|error| format!("{}: {error}", target.display()))?;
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
    Ok(())
}

fn indirect() -> Result<Case, String> {
    let case = harness_consumer("indirect");
    without_prebuilts(
        &case,
        "bazel_dep(name = \"mid\", version = \"0.0.0\")\nlocal_path_override(module_name = \"mid\", path = \"mid\")\nlocal_path_override(module_name = \"own_cc\", path = \"own_cc\")\n",
        &rules_flutter_override(),
    )?;
    let rules = rules_dx_root()?;
    case.write("patches/rules_flutter/BUILD.bazel", "");
    for patch in compose::RULES_FLUTTER_PATCHES {
        let rel = format!("patches/rules_flutter/{patch}.patch");
        case.write(&rel, &dx_testing::read_text(&rules.join(&rel)));
    }
    case.write(
        "mid/MODULE.bazel",
        &format!(
            "module(name = \"mid\", version = \"0.0.0\")\n{}bazel_dep(name = \"own_cc\", version = \"0.0.0\")\nbazel_dep(name = \"rules_cc\", version = \"{}\")\n",
            rules_dx_dep()?,
            dx_versions::RULES_CC_VERSION,
        ),
    );
    case.write("mid/BUILD.bazel", "");
    case.write(
        "mid/cc.bzl",
        "load(\"@rules_cc//cc:cc_binary.bzl\", _cc_binary = \"cc_binary\")\n\ncc_binary = _cc_binary\n",
    );
    write_own_cc(&case)?;
    case.write(".bazelrc", "");
    case.write("probe.bzl", PROBE);
    case.write("main.c", "int main(void) { return 0; }\n");
    case.write(
        "BUILD.bazel",
        "load(\"@mid//:cc.bzl\", \"cc_binary\")\nload(\":probe.bzl\", \"probe\")\n\nprobe(name = \"probe\")\n\ncc_binary(\n    name = \"main\",\n    srcs = [\"main.c\"],\n)\n",
    );
    Ok(case)
}

const HERMETIC_MANIFEST_ENV: &str = "DX_HERMETIC_MANIFEST";

/// # Errors
///
/// Returns `Err` when `DX_HERMETIC_MANIFEST` names no manifest that parses.
pub fn hermetic_manifest() -> Result<hermetic::Manifest, String> {
    let rel = std::env::var(HERMETIC_MANIFEST_ENV)
        .map_err(|error| format!("{HERMETIC_MANIFEST_ENV}: {error}; it must name the manifest"))?;
    let text = dx_testing::read_text(&dx_testing::resolve_runfiles(&rel));
    let base = std::env::current_dir().map_err(|error| format!("runfiles cwd: {error}"))?;
    hermetic::parse_manifest(&text, &base)
}

/// Stages the hermetic qualification consumer that `DX_HERMETIC_MANIFEST` describes as `name`.
///
/// # Errors
///
/// Returns `Err` when the manifest or an input it names is missing.
pub fn hermetic(name: &str) -> Result<Case, String> {
    let manifest = hermetic_manifest()?;
    let source = hermetic::source_tree(&manifest)?;
    let case = dx_nested::case(name);
    hermetic::materialize(&manifest, case.root(), &source, "cc")?;
    if cfg!(windows) {
        let rc = std::fs::read_to_string(case.root().join(".bazelrc")).unwrap_or_default();
        case.write(
            ".bazelrc",
            &format!("{rc}\nstartup --windows_enable_symlinks\n"),
        );
    }
    Ok(case)
}

/// The commands a hermetic qualification runs, each on the manifest's platform.
pub struct HermeticCommands {
    pub test: Vec<String>,
    /// `(label, marker, build)`: building `label` fails naming `marker`.
    pub failures: Vec<(String, String, Vec<String>)>,
    pub coverage: Option<Vec<String>>,
}

impl HermeticCommands {
    fn steps(self) -> Vec<Step> {
        let mut steps = vec![Step {
            args: self.test,
            succeeds: true,
        }];
        steps.extend(self.failures.into_iter().map(|(_, _, args)| Step {
            args,
            succeeds: false,
        }));
        steps.extend(self.coverage.map(|args| Step {
            args,
            succeeds: true,
        }));
        steps
    }
}

#[must_use]
pub fn hermetic_commands(manifest: &hermetic::Manifest) -> HermeticCommands {
    let on_platform = |mut args: Vec<String>| {
        if !manifest.platform.is_empty() {
            args.push(format!("--platforms={}", manifest.platform));
        }
        args
    };
    let mut test = owned(&["test", "--test_output=errors"]);
    test.extend(manifest.patterns.iter().cloned());
    if !manifest.coverage.is_empty() {
        test.push(format!("@{}//dx:generate_check", manifest.repo_name));
    }
    let failures = manifest
        .failures
        .iter()
        .map(|(label, marker)| {
            (
                label.clone(),
                marker.clone(),
                on_platform(vec!["build".to_owned(), label.clone()]),
            )
        })
        .collect();
    let coverage = (!manifest.coverage.is_empty()).then(|| {
        let mut args = owned(&["coverage", "--combined_report=lcov", "--test_output=errors"]);
        args.extend(manifest.coverage.iter().cloned());
        on_platform(args)
    });
    HermeticCommands {
        test: on_platform(test),
        failures,
        coverage,
    }
}

/// # Errors
///
/// Returns `Err` when `DX_COREUTILS` names no applet.
pub fn hermetic_env() -> Result<Env, String> {
    if cfg!(windows) {
        return Ok(Env::new());
    }
    let applets = dx_testing::env_files("DX_COREUTILS");
    let dir = applets
        .first()
        .and_then(|file| file.parent())
        .ok_or("DX_COREUTILS names no applet")?;
    let dir = std::path::absolute(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let (key, bash) = hermetic::UNIX_BAZEL_SH
        .split_once('=')
        .ok_or("UNIX_BAZEL_SH is not KEY=VALUE")?;
    Ok(vec![
        ("PATH", dir.to_string_lossy().into_owned()),
        (key, bash.to_owned()),
    ])
}

const APPLE_PREFIX: &str = "apple/tests/consumer/";

const STORED_MODULE: &str = "consumer.MODULE.bazel";

const SHARE_BUILD: &str = "load(\"@rules_dx//apple:defs.bzl\", \"apple_ios_lib\")\n\napple_ios_lib(\n    name = \"share\",\n    srcs = [\"share.rs\"],\n    platform = \"@rules_dx//apple:ios_sim_arm64\",\n)\n";

const SHARE_RS: &str = "/// Returns the number of items the phone app shares.\n#[unsafe(no_mangle)]\npub extern \"C\" fn share_count() -> u32 {\n    1\n}\n";

fn apple_files() -> Result<BTreeMap<String, String>, String> {
    let snapshot = dx_testing::rlocation(dx_testing::env_text("DX_CONSUMER_JSON").trim())
        .map_err(|error| format!("DX_CONSUMER_JSON: {error}"))?;
    let files: BTreeMap<String, String> =
        dx_testing::serde_json::from_str(&dx_testing::read_text(&snapshot))
            .map_err(|error| format!("{}: {error}", snapshot.display()))?;
    Ok(files
        .into_iter()
        .filter_map(|(path, text)| Some((path.strip_prefix(APPLE_PREFIX)?.to_owned(), text)))
        .collect())
}

/// Points `bazel_tools`' Xcode config at `apple_support`'s, which sees every installed Xcode.
fn host_xcodes() -> String {
    format!(
        "bazel_dep(name = \"apple_support\", version = \"{}\")\n\
         apple_xcode = use_extension(\"@apple_support//xcode:xcode_configure.bzl\", \"xcode_configure_extension\")\n\
         use_repo(apple_xcode, apple_local_config_xcode = \"local_config_xcode\")\n\
         bazel_xcode = use_extension(\"@bazel_tools//tools/osx:xcode_configure.bzl\", \"xcode_configure_extension\")\n\
         override_repo(bazel_xcode, local_config_xcode = \"apple_local_config_xcode\")\n",
        dx_versions::TESTED_APPLE_SUPPORT,
    )
}

fn apple() -> Result<Case, String> {
    let files = apple_files()?;
    let stored = files
        .get(STORED_MODULE)
        .ok_or_else(|| format!("{APPLE_PREFIX}{STORED_MODULE} is missing from the snapshot"))?;
    let source = dx_testing::rules_dx_source()?;
    let case = Case::consumer_at("apple_consumer", &source, "");
    write_rules_py_patches(case.root(), &source)?;
    let mut extra = format!(
        "{}{}{}{}{}",
        module_body(stored),
        rules_py_override(),
        rules_flutter_override(),
        write_root_patch_overrides(case.root(), &source)?,
        built_tool_assets(&[])?,
    );
    extra.push_str(&host_xcodes());
    extra.push_str(&write_root_patch_override(
        case.root(),
        &source,
        "apple_support",
        &["toolchains_gate.patch"],
    )?);
    extra.push_str(&write_root_patch_override(
        case.root(),
        &source,
        "rules_swift",
        &[],
    )?);
    let version = dx_testing::rules_dx_version(&source)?;
    case.write("MODULE.bazel", &consumer_module(&source, &version, &extra));
    for (rel, text) in &files {
        if rel != STORED_MODULE {
            case.write(rel, text);
        }
    }
    case.write("share/BUILD.bazel", SHARE_BUILD);
    case.write("share/share.rs", SHARE_RS);
    Ok(case)
}
