//! The nested consumer setup the release consumer tests share: a `dx init` consumer with the rules_dx
//! patches, the tools this build made, and nested Bazel runs that report their stages.

#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "test helper: a failed setup fails the test"
)]

use dx_adopt::user_patches::consumer_text;
use dx_nested::Case;
use dx_nested::compose::{built_tool_assets, rules_dx_override, write_root_patch_override};
use dx_release_tools::candidate::file_url;
use dx_testing::{Run, read_text, resolve_runfiles, write_text};
use prebuilt_guard::{bundle_tools, stub_bundle};

pub mod dx_commands;

static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// Writes `name` as the next stage of `test`, with the seconds since the first stage, to the
/// uncaptured stderr.
pub fn stage(test: &str, name: &str) {
    use std::io::Write;
    let elapsed = START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs();
    writeln!(std::io::stderr(), "{test}: [{elapsed}s] {name}").expect("stderr is writable");
}

/// Asserts `run` passed; a failing run's last lines also go to the uncaptured stderr, so a test
/// killed by its timeout still shows them.
pub fn ok(run: &Run, what: &str) {
    if run.status.code() != Some(0) {
        use std::io::Write;
        let combined = run.combined();
        let lines: Vec<&str> = combined.lines().collect();
        let tail = lines[lines.len().saturating_sub(80)..].join("\n");
        writeln!(std::io::stderr(), "{what} failed:\n{tail}").expect("stderr is writable");
    }
    assert_eq!(run.status.code(), Some(0), "{what}: {}", run.combined());
}

/// The `PATH` of the nested commands: the directory of the hermetic coreutils applets.
fn nested_path() -> String {
    let applets = dx_testing::env_files("DX_COREUTILS");
    applets[0]
        .parent()
        .expect("applet directory")
        .to_string_lossy()
        .into_owned()
}

/// On Windows, the MSYS bash the nested Bazel runs shell rules with: `BAZEL_SH`, then Git's
/// and MSYS2's default install.
fn windows_bash() -> Option<String> {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
    let program_files =
        std::env::var("ProgramFiles").unwrap_or_else(|_| format!(r"{drive}\Program Files"));
    std::env::var("BAZEL_SH")
        .ok()
        .filter(|bash| !bash.is_empty())
        .into_iter()
        .chain([
            format!(r"{program_files}\Git\usr\bin\bash.exe"),
            format!(r"{drive}\msys64\usr\bin\bash.exe"),
        ])
        .find(|bash| std::path::Path::new(bash).is_file())
}

/// The environment of the nested commands: `PATH` is `nested_path`, and `BAZEL_SH` names the bash
/// repository `patch_cmds` run with, `windows_bash` on Windows and `/bin/bash` elsewhere.
pub fn nested_env() -> Vec<(&'static str, String)> {
    let bash = if cfg!(windows) {
        windows_bash().unwrap_or_else(|| panic!("no MSYS bash: set BAZEL_SH"))
    } else {
        "/bin/bash".to_owned()
    };
    vec![("PATH", nested_path()), ("BAZEL_SH", bash)]
}

/// Runs nested Bazel in `case` with `nested_env`.
pub fn bazel(case: &Case, args: &[&str]) -> Run {
    let env = nested_env();
    let pairs: Vec<(&str, &str)> = env
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    case.bazel_with(args, &pairs)
}

/// The root rules_python patches the release consumers leave out. lock_extension.patch locks the python
/// extension per host, and one release lock serves every platform.
pub const RULES_PYTHON_SKIP: [&str; 1] = ["lock_extension.patch"];

/// The symlink line `docs/cli/commands/windows.md` has a Windows user add to `.bazelrc` or `user.bazelrc`.
pub const WINDOWS_SYMLINKS: &str = "startup:windows --windows_enable_symlinks\n";

/// The root asset lines that serve the tools this test built and each Python tool from a stub archive
/// written under `TEST_TMPDIR/<stubs>`, as a release serves those tools from archives.
pub fn built_dx_asset(stubs: &str) -> String {
    let sha256 = |path: &std::path::Path| {
        dx_testing::sha256_file(path).unwrap_or_else(|error| panic!("{error}"))
    };
    let stubs: Vec<(String, String, String)> = python_tool_stubs(stubs)
        .into_iter()
        .map(|(tool, archive)| (tool, file_url(&archive), sha256(&archive)))
        .collect();
    let stubs: Vec<(&str, &str, &str)> = stubs
        .iter()
        .map(|(tool, url, sha256)| (tool.as_str(), url.as_str(), sha256.as_str()))
        .collect();
    built_tool_assets(&stubs).unwrap_or_else(|error| panic!("{error}"))
}

fn python_tool_stubs(stubs: &str) -> Vec<(String, std::path::PathBuf)> {
    let targets = resolve_runfiles(
        &std::env::var("DX_PREBUILT_PYTHON_HUB_TARGETS")
            .expect("DX_PREBUILT_PYTHON_HUB_TARGETS must name the Python tools"),
    );
    let tools = bundle_tools(&read_text(&targets)).unwrap_or_else(|error| panic!("{error}"));
    let dir = std::path::PathBuf::from(dx_testing::env_text("TEST_TMPDIR").trim()).join(stubs);
    std::fs::create_dir_all(&dir)
        .unwrap_or_else(|error| panic!("create {}: {error}", dir.display()));
    tools
        .iter()
        .map(|tool| {
            let archive = dir.join(format!("{}.tar.gz", tool.name));
            let bytes = stub_bundle(tool, cfg!(windows))
                .unwrap_or_else(|error| panic!("stub {}: {error}", tool.name));
            std::fs::write(&archive, bytes)
                .unwrap_or_else(|error| panic!("write {}: {error}", archive.display()));
            (tool.name.clone(), archive)
        })
        .collect()
}

/// The `.bazelrc` the consumer starts with: the preset's `//config:toolchains` lines, which a
/// source-built dx needs before `dx init` writes the preset, and on Windows the preset's Windows
/// lines and `WINDOWS_SYMLINKS`.
pub fn write_source_dx_rc(case: &Case) {
    let mut rc = String::from("common --enable_platform_specific_config\n");
    rc.extend(
        dx_testing::preset_rc()
            .lines()
            .filter(|line| {
                (cfg!(windows) && line.contains(":windows "))
                    || line.contains("//config:toolchains")
            })
            .map(|line| format!("{line}\n")),
    );
    rc.push_str(initial_rc());
    write_text(&case.root().join(".bazelrc"), &rc);
}

/// The `.bazelrc` lines a user has before `dx init`: `WINDOWS_SYMLINKS` on Windows, none elsewhere.
fn initial_rc() -> &'static str {
    if cfg!(windows) { WINDOWS_SYMLINKS } else { "" }
}

/// The sorted names of the repos in the case's output base.
pub fn external_repos(case: &Case) -> String {
    let info = bazel(case, &["info", "output_base"]);
    let external = std::path::PathBuf::from(info.stdout.trim()).join("external");
    let mut names: Vec<String> = std::fs::read_dir(&external)
        .unwrap_or_else(|error| panic!("read {}: {error}", external.display()))
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('@') && !name.ends_with('@'))
        .collect();
    names.sort();
    names.join(" ")
}

/// Runs nested Bazel with `args` in `case` as stage `what` of `test`, and asserts it passed.
pub fn run_in(test: &str, case: &Case, args: &[&str], what: &str) -> Run {
    crate::stage(test, what);
    let run = bazel(case, args);
    if run.status.code() != Some(0) {
        report_test_logs(case, what);
    }
    ok(&run, what);
    run
}

/// Copies the consumer's `test.log` files to the undeclared outputs and writes their heads to
/// the uncaptured stderr.
fn report_test_logs(case: &Case, what: &str) {
    use std::io::Write;
    let Some(outputs) = std::env::var_os("TEST_UNDECLARED_OUTPUTS_DIR") else {
        return;
    };
    let dest = std::path::Path::new(&outputs).join("consumer_testlogs");
    let heads = dx_testing::copy_test_logs(&case.root().join("bazel-testlogs"), &dest);
    writeln!(std::io::stderr(), "{what} consumer test logs:{heads}").expect("stderr is writable");
}

/// Gives the consumer the patch files named by `rules_py_override` and `rules_flutter_override` and the lockfile's crate patches, which resolve in the root module.
pub fn copy_rules_py_patches(source: &std::path::Path, case: &Case) {
    for package in [
        "rules_py",
        "rules_flutter",
        "rules_rust",
        "llvm",
        "windows_support",
        "ring",
        "gomod-parser",
    ] {
        copy_patches(source, case, package);
    }
}

/// Repeats the root `apple_support` (without `toolchains_gate.patch`) and `rules_swift` overrides
/// and copies their patches into `root`.
pub fn apple_overrides(source: &std::path::Path, root: &std::path::Path) -> String {
    [
        ("apple_support", &["toolchains_gate.patch"][..]),
        ("rules_swift", &[][..]),
    ]
    .into_iter()
    .map(|(module, skip)| {
        write_root_patch_override(root, source, module, skip)
            .unwrap_or_else(|error| panic!("{error}"))
    })
    .collect()
}

fn copy_patches(source: &std::path::Path, case: &Case, package: &str) {
    let dir = source.join("patches").join(package);
    let entries =
        std::fs::read_dir(&dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
    for entry in entries {
        let path = entry.unwrap_or_else(|error| panic!("{error}")).path();
        if path
            .extension()
            .is_some_and(|extension| extension == "patch")
        {
            let name = path.file_name().unwrap_or_default();
            write_text(
                &case.root().join("patches").join(package).join(name),
                &consumer_text(&read_text(&path)),
            );
        }
    }
    write_text(
        &case
            .root()
            .join("patches")
            .join(package)
            .join("BUILD.bazel"),
        "exports_files(glob([\"*.patch\"]))\n",
    );
}

/// Writes the rules_dx patches `dx generate --apply` gives `case`, except those of the `leave_out` modules.
pub fn write_rules_dx_patches(case: &Case, leave_out: &[&str]) {
    let modules = dx_adopt::user_patches::MODULES
        .iter()
        .filter(|module| !leave_out.contains(&module.name));
    let plan = dx_adopt::user_patches::plan_with(case.root(), modules)
        .unwrap_or_else(|error| panic!("plan the rules_dx patches: {error}"));
    assert!(plan.notes.is_empty(), "{:?}", plan.notes);
    dx_adopt::user_patches::apply(case.root(), &plan)
        .unwrap_or_else(|error| panic!("write the rules_dx patches: {error}"));
}

/// Runs `dx <init>` in the empty `case`, then gives its module the local rules_dx, the rules_dx
/// patches and the tools this build made, logging the stages as `test`.
pub fn init_consumer(
    case: &Case,
    source: &std::path::Path,
    dx: &std::path::Path,
    init: &[String],
    test: &str,
) {
    let root = case.root().to_string_lossy().into_owned();
    let env = nested_env();
    let mut pairs: Vec<(&str, &str)> = env
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    pairs.push(("BUILD_WORKSPACE_DIRECTORY", root.as_str()));
    let what = format!("dx {}", init.join(" "));
    // A local test's case root sits under its execroot, whose MODULE.bazel discovery would pick.
    let workspace = format!("--workspace={root}");
    let mut args: Vec<&str> = init.iter().map(String::as_str).collect();
    args.push(&workspace);
    crate::stage(test, &what);
    let run = case.run(dx, &args, &pairs);
    ok(&run, &what);
    for name in ["MODULE.bazel", ".bazelversion"] {
        assert!(
            case.root().join(name).is_file(),
            "dx init --apply writes {name} in an empty directory"
        );
    }
    for package in ["ring", "gomod-parser"] {
        copy_patches(source, case, package);
    }
    let module_path = case.root().join("MODULE.bazel");
    let mut module = read_text(&module_path);
    module.push('\n');
    module.push_str(&rules_dx_override(source));
    module.push_str(&built_dx_asset(test));
    write_text(&module_path, &module);
    write_rules_dx_patches(case, &[]);
    if cfg!(windows) {
        let rc_path = case.root().join(".bazelrc");
        let rc = std::fs::read_to_string(&rc_path).unwrap_or_default();
        write_text(&rc_path, &format!("{WINDOWS_SYMLINKS}{rc}"));
    }
}
