use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use dx_nested::compose::{built_tool_assets, rules_dx_override};
use dx_nested::{self as nested, Case, footprint, plain_fixture};
use dx_testing::{Run, read_text, resolve_runfiles, rules_dx_source, rules_dx_version, write_text};

fn ok(run: &Run, what: &str) {
    assert_eq!(run.status.code(), Some(0), "{what}: {}", run.combined());
}

fn timed(what: &str, step: impl FnOnce() -> Run) {
    let started = Instant::now();
    let run = step();
    eprintln!("step {what}: {:.1} s", started.elapsed().as_secs_f64());
    ok(&run, what);
}

const SHAPES_MAIN_BUILD: &str = r#"load("@rules_dx//cc:defs.bzl", "cc_binary")

cc_binary(
    name = "shapes_main",
    srcs = ["shapes_main.cc"],
    deps = ["//native_cpp"],
)
"#;

const WORKSPACE_INCLUDE: &str = "#include \"examples/adopt-polyglot/";

fn copy_sources(from: &Path, to: &Path) {
    let entries = std::fs::read_dir(from).unwrap_or_else(|error| panic!("read {from:?}: {error}"));
    for entry in entries {
        let entry = entry.unwrap_or_else(|error| panic!("read {from:?}: {error}"));
        let name = entry.file_name();
        let path = entry.path();
        if path.is_dir() {
            copy_sources(&path, &to.join(&name));
        } else if name != "BUILD.bazel" && name != "README.md" {
            let target = to.join(&name);
            std::fs::create_dir_all(to).unwrap_or_else(|error| panic!("mkdir {to:?}: {error}"));
            let bytes =
                std::fs::read(&path).unwrap_or_else(|error| panic!("read {path:?}: {error}"));
            let bytes = match path.extension().and_then(|ext| ext.to_str()) {
                Some("cc" | "h") => String::from_utf8_lossy(&bytes)
                    .replace(WORKSPACE_INCLUDE, "#include \"")
                    .into_bytes(),
                _ => bytes,
            };
            std::fs::write(&target, bytes)
                .unwrap_or_else(|error| panic!("write {target:?}: {error}"));
        }
    }
}

fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, files: &mut BTreeMap<String, Vec<u8>>) {
        let entries =
            std::fs::read_dir(dir).unwrap_or_else(|error| panic!("read {dir:?}: {error}"));
        for entry in entries {
            let path = entry
                .unwrap_or_else(|error| panic!("read {dir:?}: {error}"))
                .path();
            let name = path.file_name().map(|name| name.to_string_lossy());
            if name.is_some_and(|name| name.starts_with("bazel-")) {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, files);
            } else {
                let rel = path.strip_prefix(root).unwrap_or(&path);
                let bytes =
                    std::fs::read(&path).unwrap_or_else(|error| panic!("read {path:?}: {error}"));
                files.insert(rel.to_string_lossy().into_owned(), bytes);
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(root, root, &mut files);
    files
}

fn dx(case: &Case, args: &[&str]) -> Run {
    let rel = std::env::var("DX_BIN").unwrap_or_else(|_| panic!("DX_BIN must name dx"));
    let workspace = case.root().to_string_lossy().into_owned();
    let scratch = dx_test_scratch::scratch("adopt-polyglot-home").unwrap();
    let home = scratch.path().to_string_lossy().into_owned();
    let applets = dx_testing::env_files("DX_COREUTILS");
    let path = applets[0]
        .parent()
        .expect("applet directory")
        .to_string_lossy()
        .into_owned();
    let mut argv: Vec<&str> = vec![args[0], "--workspace", workspace.as_str()];
    argv.extend_from_slice(&args[1..]);
    case.run(
        &resolve_runfiles(&rel),
        &argv,
        &[("HOME", home.as_str()), ("PATH", path.as_str())],
    )
}

#[test]
fn the_polyglot_example_adopts_and_tests_green() {
    let source = rules_dx_source().unwrap_or_else(|error| panic!("{error}"));
    let case = nested::case("adopt_polyglot");
    let root = case.root().to_path_buf();
    let example = resolve_runfiles("examples/adopt-polyglot/Cargo.toml");
    copy_sources(example.parent().unwrap_or(&example), &root);
    write_text(&root.join("native_cpp/main/BUILD.bazel"), SHAPES_MAIN_BUILD);
    write_text(
        &root.join(".bazelversion"),
        &read_text(&source.join(".bazelversion")),
    );
    write_text(
        &root.join("MODULE.bazel"),
        &format!(
            "module(name = \"adopt_polyglot\")\n\nbazel_dep(name = \"rules_dx\", version = \"{}\")\n{}{}",
            rules_dx_version(&source).unwrap_or_else(|error| panic!("{error}")),
            rules_dx_override(&source),
            built_tool_assets(&[]).unwrap_or_else(|error| panic!("{error}")),
        ),
    );
    let plan = dx_adopt::plan_user_patches(&root)
        .unwrap_or_else(|error| panic!("plan the rules_dx patches: {error}"));
    assert!(plan.notes.is_empty(), "{:?}", plan.notes);
    dx_adopt::user_patches::apply(&root, &plan)
        .unwrap_or_else(|error| panic!("write the rules_dx patches: {error}"));
    case.use_lock("adopt_polyglot");
    let init: &[&str] = if cfg!(windows) {
        &[
            "init",
            "--apply",
            "--accept-license",
            "visual-studio-build-tools",
        ]
    } else {
        &["init", "--apply"]
    };

    timed("dx init --apply", || dx(&case, init));
    timed("bazel shutdown", || case.bazel(&["shutdown"]));
    timed("dx test //...", || dx(&case, &["test", "//..."]));
    let warm = cfg!(target_os = "linux").then(|| {
        let warm = plain_fixture::measure_warm(&case).unwrap_or_else(|error| panic!("{error}"));
        eprintln!("warm adopt_polyglot after_test: {}", warm.to_json());
        warm
    });
    if cfg!(any(target_os = "linux", target_os = "macos")) {
        plain_fixture::assert_prebuilt_runtimes(&case, "//native_cpp/main:shapes_main")
            .unwrap_or_else(|error| panic!("{error}"));
    }
    if let Some(warm) = warm {
        let budget: dx_testing::serde_json::Value =
            dx_testing::serde_json::from_str(&read_text(&resolve_runfiles(
                &std::env::var("DX_ADOPT_POLYGLOT_BUDGET")
                    .unwrap_or_else(|_| panic!("DX_ADOPT_POLYGLOT_BUDGET must name the budget")),
            )))
            .unwrap_or_else(|error| panic!("adopt_polyglot_budget.json: {error}"));
        if let Err(error) = footprint::check_warm_budget(&warm, &budget["after_test"]) {
            panic!("adopt_polyglot warm after_test:\n{error}");
        }
    }

    let before = snapshot(&root);
    timed("second dx init --apply", || dx(&case, init));
    assert!(
        snapshot(&root) == before,
        "init and generate changed the adopted tree"
    );

    let module = read_text(&root.join("MODULE.bazel"));
    for call in ["cargo.from_cargo", "uv.project", "npm_translate_lock"] {
        assert_eq!(
            module.matches(call).count(),
            1,
            "MODULE.bazel must hold one {call}:\n{module}"
        );
    }
}
