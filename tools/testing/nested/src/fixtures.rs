use std::path::{Path, PathBuf};

use std::collections::BTreeMap;

use dx_nested::compose::{
    built_tool_assets, module_body, rules_flutter_override, rules_py_override,
    write_root_patch_override, write_root_patch_overrides, write_rules_py_patches,
};
use dx_nested::{Case, compose, harness_consumer};

type Env = Vec<(&'static str, String)>;

pub struct Fixture {
    pub name: &'static str,
    stage: fn() -> Result<Case, String>,
    env: fn() -> Result<Env, String>,
}

impl Fixture {
    /// # Errors
    ///
    /// Returns `Err` when a staged input is missing.
    pub fn stage(&self) -> Result<Case, String> {
        (self.stage)()
    }

    /// # Errors
    ///
    /// Returns `Err` when an input the environment names is missing.
    pub fn env(&self) -> Result<Env, String> {
        (self.env)()
    }
}

fn no_env() -> Result<Env, String> {
    Ok(Env::new())
}

pub const FIXTURES: &[Fixture] = &[
    Fixture {
        name: "apple",
        stage: apple,
        env: no_env,
    },
    Fixture {
        name: "bare_cc",
        stage: bare_cc,
        env: no_env,
    },
    Fixture {
        name: "cpp_rust",
        stage: cpp_rust,
        env: hermetic_env,
    },
    Fixture {
        name: "dart_default_sdk",
        stage: dart_default_sdk,
        env: no_env,
    },
    Fixture {
        name: "harness",
        stage: harness,
        env: no_env,
    },
    Fixture {
        name: "indirect",
        stage: indirect,
        env: no_env,
    },
    Fixture {
        name: "ruby_only",
        stage: ruby_only,
        env: no_env,
    },
    Fixture {
        name: "stock_rules_rust",
        stage: stock_rules_rust,
        env: no_env,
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

/// # Panics
///
/// Panics when the fixture is unknown or cannot be staged.
#[must_use]
#[track_caller]
#[expect(clippy::panic, reason = "test helper: a failed setup fails the test")]
pub fn stage(name: &str) -> Case {
    find(name)
        .and_then(Fixture::stage)
        .unwrap_or_else(|error| panic!("fixture {name}: {error}"))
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

pub const BARE_CC_BUILD: &str = "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\n\ncc_library(\n    name = \"lib\",\n    srcs = [\"lib.cc\"],\n)\n";

pub const RUBY_BUILD: &str = "load(\"@rules_dx//ruby:defs.bzl\", \"ruby_binary\")\n\nruby_binary(\n    name = \"bin\",\n    srcs = [\"lib.rb\"],\n    main = \"lib.rb\",\n)\n";

pub const DART_PROBE: &str = r#"def _impl(_ctx):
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

fn module(case: &Case) -> String {
    dx_testing::read_text(&case.root().join("MODULE.bazel"))
}

fn harness() -> Result<Case, String> {
    let case = harness_consumer("harness");
    case.write("BUILD.bazel", "");
    Ok(case)
}

fn without_prebuilts(name: &str) -> Case {
    let case = harness_consumer(name);
    let module = module(&case).replace(&compose::rules_dx_from_source("rules_dx"), "");
    case.write("MODULE.bazel", &module);
    case
}

fn stock_rules_rust() -> Result<Case, String> {
    let case = without_prebuilts("stock_rules_rust");
    case.write(
        "BUILD.bazel",
        "load(\"@rules_dx//rust:defs.bzl\", \"rust_library\")\n\nrust_library(\n    name = \"lib\",\n    srcs = [\"lib.rs\"],\n)\n",
    );
    case.write("lib.rs", "");
    Ok(case)
}

fn guard(name: &str, build: &str) -> Case {
    let case = without_prebuilts(name);
    case.write("BUILD.bazel", build);
    case.write("lib.cc", "");
    case.write("lib.rb", "");
    case
}

fn bare_cc() -> Result<Case, String> {
    let case = guard("bare_cc", BARE_CC_BUILD);
    let rules = rules_dx_root()?;
    let mut module = module(&case);
    for pinned in PINNED_BY_BARE_CC {
        module.push_str(&compose::write_root_patch_override(
            case.root(),
            &rules,
            pinned,
            &[],
        )?);
    }
    case.write("MODULE.bazel", &module);
    Ok(case)
}

fn ruby_only() -> Result<Case, String> {
    Ok(guard("ruby_only", RUBY_BUILD))
}

fn dart_default_sdk() -> Result<Case, String> {
    let case = guard(
        "dart_default_sdk",
        "load(\":probe.bzl\", \"probe\")\n\nprobe(name = \"probe\")\n",
    );
    case.write("probe.bzl", DART_PROBE);
    let mut module = module(&case);
    module.push_str(&compose::write_root_patch_override(
        case.root(),
        &rules_dx_root()?,
        "rules_dart",
        &[],
    )?);
    module.push_str(
        "bazel_dep(name = \"rules_dart\", version = \"0.10.0\")\ndart = use_extension(\"@rules_dart//dart:extensions.bzl\", \"dart\")\ndart.toolchain(name = \"alt\", dart_version = \"3.14.1\")\ndart.use_sdk(name = \"alt\")\n",
    );
    case.write("MODULE.bazel", &module);
    Ok(case)
}

fn write_own_cc(case: &Case) -> Result<(), String> {
    let tool = format!("own_cc_tool{}", std::env::consts::EXE_SUFFIX);
    case.write(
        "own_cc/MODULE.bazel",
        "module(name = \"own_cc\", version = \"0.0.0\")\nbazel_dep(name = \"rules_cc\", version = \"0.2.28\")\nregister_toolchains(\"//:toolchain\")\n",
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
    let module = module(&case);
    let dep = rules_dx_dep()?;
    let from_source = compose::rules_dx_from_source("rules_dx");
    if !module.contains(&dep) || !module.contains(&from_source) {
        return Err(format!(
            "the harness module lacks the rules_dx dep or its prebuilt tags:\n{module}"
        ));
    }
    let module = module.replace(&from_source, "").replace(
        &dep,
        "bazel_dep(name = \"mid\", version = \"0.0.0\")\nlocal_path_override(module_name = \"mid\", path = \"mid\")\nlocal_path_override(module_name = \"own_cc\", path = \"own_cc\")\n",
    );
    case.write(
        "MODULE.bazel",
        &format!("{module}{}", compose::rules_flutter_override()),
    );
    let rules = rules_dx_root()?;
    case.write("patches/rules_flutter/BUILD.bazel", "");
    for patch in compose::RULES_FLUTTER_PATCHES {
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

fn hermetic_manifest() -> Result<hermetic::Manifest, String> {
    let rel = std::env::var(HERMETIC_MANIFEST_ENV)
        .map_err(|error| format!("{HERMETIC_MANIFEST_ENV}: {error}; it must name the manifest"))?;
    let text = dx_testing::read_text(&dx_testing::resolve_runfiles(&rel));
    let base = std::env::current_dir().map_err(|error| format!("runfiles cwd: {error}"))?;
    hermetic::parse_manifest(&text, &base)
}

fn cpp_rust() -> Result<Case, String> {
    let manifest = hermetic_manifest()?;
    let source = hermetic::source_tree(&manifest)?;
    let case = dx_nested::case("cpp_rust");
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

fn host_xcodes_override(apple_support: &str) -> Result<String, String> {
    let version = apple_support
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("version = \"")?
                .strip_suffix("\",")
                .map(str::to_owned)
        })
        .ok_or_else(|| format!("no version in the apple_support override:\n{apple_support}"))?;
    Ok(format!(
        "bazel_dep(name = \"apple_support\", version = \"{version}\")\n\
         apple_xcode = use_extension(\"@apple_support//xcode:xcode_configure.bzl\", \"xcode_configure_extension\")\n\
         use_repo(apple_xcode, apple_local_config_xcode = \"local_config_xcode\")\n\
         bazel_xcode = use_extension(\"@bazel_tools//tools/osx:xcode_configure.bzl\", \"xcode_configure_extension\")\n\
         override_repo(bazel_xcode, local_config_xcode = \"apple_local_config_xcode\")\n"
    ))
}

fn apple() -> Result<Case, String> {
    let files = apple_files()?;
    let module = files
        .get(STORED_MODULE)
        .ok_or_else(|| format!("{APPLE_PREFIX}{STORED_MODULE} is missing from the snapshot"))?;
    let source = dx_testing::rules_dx_source()?;
    let case = Case::consumer(
        "apple_consumer",
        &format!(
            "{}{}{}",
            module_body(module),
            rules_py_override(),
            rules_flutter_override(),
        ),
    )?;
    write_rules_py_patches(case.root(), &source)?;
    let mut root_overrides = write_root_patch_overrides(case.root(), &source)?;
    root_overrides.push_str(&built_tool_assets(&[])?);
    for (module, skip) in [
        ("apple_support", &["toolchains_gate.patch"][..]),
        ("rules_swift", &[][..]),
    ] {
        let block = write_root_patch_override(case.root(), &source, module, skip)?;
        if module == "apple_support" {
            root_overrides.push_str(&host_xcodes_override(&block)?);
        }
        root_overrides.push_str(&block);
    }
    let composed = dx_testing::read_text(&case.root().join("MODULE.bazel"));
    case.write("MODULE.bazel", &format!("{composed}{root_overrides}"));
    for (rel, text) in &files {
        if rel != STORED_MODULE {
            case.write(rel, text);
        }
    }
    case.write("share/BUILD.bazel", SHARE_BUILD);
    case.write("share/share.rs", SHARE_RS);
    Ok(case)
}
