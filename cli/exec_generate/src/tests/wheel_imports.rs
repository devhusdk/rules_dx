use super::*;
use crate::wheel_imports::{Wheel, modules, read_all, with_directives};

const UNRESOLVED: &str =
    r#"{"language":"python","kind":"unresolved_import","message":"no package","#;

fn lock_with(packages: &[&str]) -> String {
    let entries: Vec<String> = packages
        .iter()
        .map(|name| {
            format!(
                "[[package]]\nname = \"{name}\"\nversion = \"1\"\nsource = {{ path = \"{name}.whl\" }}\n"
            )
        })
        .collect();
    format!("version = 1\n{}", entries.join("\n"))
}

fn write_wheel(harness: &Harness, path: &str, files: &[&str]) {
    let mut wheel = dx_archive::ZipWriter::new();
    for file in files {
        wheel.add_file(file, b"", 0o644).expect("adds");
    }
    let bytes = wheel.finish().expect("finishes");
    fs::write(harness.workspace.join(path), bytes).expect("writes");
}

fn write_hubs(harness: &mut Harness, dirs: &[&str]) {
    let mut module =
        "module(name = \"app\")\nuv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\n"
            .to_owned();
    for dir in dirs {
        let hub = if dir.is_empty() { "pypi" } else { dir };
        write!(
            module,
            "uv.project(hub_name = \"{hub}\", lock = \"//{dir}:uv.lock\", pyproject = \"//{dir}:pyproject.toml\")\nuse_repo(uv, \"{hub}\")\n"
        )
        .expect("formats");
        let at = |file: &str| format!("{dir}/{file}").trim_start_matches('/').to_owned();
        harness.write_source(&at("BUILD.bazel"), "");
        harness.write_source(
            &at("pyproject.toml"),
            "[project]\nname = \"app\"\nversion = \"1\"\n",
        );
        harness.write_source(
            &at("uv.lock"),
            &lock_with(&["markdown-it-py", "google-api", "google-auth"]),
        );
        write_wheel(
            harness,
            &at("markdown-it-py.whl"),
            &[
                "markdown_it/__init__.py",
                "markdown_it_py-1.dist-info/RECORD",
            ],
        );
        write_wheel(
            harness,
            &at("google-api.whl"),
            &[
                "google/__init__.py",
                "google/api/a.py",
                "google/cloud/log.py",
            ],
        );
        write_wheel(
            harness,
            &at("google-auth.whl"),
            &[
                "google/__init__.py",
                "google/auth/a.py",
                "google/cloud/key/__init__.py",
            ],
        );
    }
    harness.write_source("MODULE.bazel", &module);
    pin_uv(harness);
}

fn unresolved(imports: &[(&str, &str)]) -> Vec<u8> {
    let errors: Vec<String> = imports
        .iter()
        .map(|(package, import)| {
            format!("{UNRESOLVED}\"package\":\"{package}\",\"import\":\"{import}\"}}")
        })
        .collect();
    intended_witness_failed("default", &errors.join(","))
}

fn build(harness: &Harness, path: &str) -> String {
    fs::read_to_string(harness.workspace.join(path)).expect("reads")
}

#[test]
fn an_import_maps_to_the_locked_package_whose_wheel_holds_it() {
    let mut harness = Harness::new("wheel-imports");
    write_hubs(&mut harness, &[""]);
    harness.bazel_code = 1i32;
    harness.intended = Some(unresolved(&[
        ("app", "markdown_it"),
        ("app", "google"),
        ("app", "missing"),
    ]));
    let (code, out, err) = harness.run(&["generate", "--apply", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        build(&harness, "BUILD.bazel"),
        "# gazelle:resolve python markdown_it @pypi//markdown_it_py\n"
    );
    assert!(
        err.contains("wrote Python import mappings to BUILD.bazel"),
        "{err}"
    );
    assert_eq!(
        events_of_kind(&json_events(&out), "command_started").len(),
        1
    );
    let launches = launches_past_uv(&harness);
    let (_, _, again) = harness.run(&["generate", "--apply"]);
    assert_eq!(
        (launches_past_uv(&harness), again.contains("mappings")),
        (launches.saturating_add(1), false),
        "a mapping that is there launches nothing more: {again}"
    );
}

fn launches_past_uv(harness: &Harness) -> usize {
    harness
        .build_argv
        .borrow()
        .iter()
        .filter(|argv| {
            !argv
                .first()
                .is_some_and(|program| program.ends_with(dx_env_vars::UV_BIN))
        })
        .count()
}

fn noticed(package: &str, import: &str) -> Vec<u8> {
    let mut witness: serde_json::Value =
        serde_json::from_slice(&intended_witness("default", true, "", "")).expect("parses");
    witness["dep_notices"] = serde_json::json!([{
        "path": format!("{package}/BUILD.bazel"),
        "message": "no package",
        "unresolved": {"language": "python", "package": package, "import": import},
    }]);
    serde_json::to_vec(&witness).expect("writes")
}

#[test]
fn an_import_of_a_target_you_named_maps_too() {
    let mut harness = Harness::new("wheel-imports-named");
    write_hubs(&mut harness, &[""]);
    harness.intended = Some(noticed("app", "markdown_it"));
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        build(&harness, "BUILD.bazel"),
        "# gazelle:resolve python markdown_it @pypi//markdown_it_py\n"
    );
    assert_eq!(launches_past_uv(&harness), 2, "{out}{err}");
}

#[test]
fn an_unreadable_wheel_only_warns_when_every_import_maps() {
    let mut harness = Harness::new("wheel-imports-named-unread");
    write_hubs(&mut harness, &[""]);
    harness.write_source("google-auth.whl", "not a zip");
    harness.intended = Some(noticed("app", "markdown_it"));
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(err.contains("Python wheels not read"), "{err}");
    assert_eq!(
        build(&harness, "BUILD.bazel"),
        "# gazelle:resolve python markdown_it @pypi//markdown_it_py\n"
    );
}

#[test]
fn packages_that_share_a_folder_map_by_the_shortest_name_only_one_has() {
    let mut harness = Harness::new("wheel-imports-shared");
    write_hubs(&mut harness, &[""]);
    harness.bazel_code = 1i32;
    harness.intended = Some(intended_witness_failed(
        "default",
        &format!(
            "{UNRESOLVED}\"package\":\"app\",\"import\":\"google\",\"modules\":[{}]}}",
            [
                "google.api.a.Call",
                "google.auth.a.Login",
                "google.auth.b",
                "google.cloud",
                "google.cloud.key.Key",
                "google.cloud.log.write",
                "google.missing.a",
            ]
            .map(|module| format!("\"{module}\""))
            .join(",")
        ),
    ));
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        build(&harness, "BUILD.bazel"),
        "# gazelle:resolve python google.api @pypi//google_api\n\
         # gazelle:resolve python google.auth @pypi//google_auth\n\
         # gazelle:resolve python google.cloud.key @pypi//google_auth\n\
         # gazelle:resolve python google.cloud.log @pypi//google_api\n"
    );
}

#[test]
fn a_mapping_uses_the_name_that_use_repo_gives_the_hub() {
    let mut harness = Harness::new("wheel-imports-renamed");
    write_hubs(&mut harness, &[""]);
    let module = build(&harness, "MODULE.bazel")
        .replace("hub_name = \"pypi\"", "hub_name = \"team_pypi\"")
        .replace(
            "use_repo(uv, \"pypi\")",
            "use_repo(uv, pypi = \"team_pypi\")",
        );
    harness.write_source("MODULE.bazel", &module);
    harness.bazel_code = 1i32;
    harness.intended = Some(unresolved(&[("app", "markdown_it")]));
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        build(&harness, "BUILD.bazel"),
        "# gazelle:resolve python markdown_it @pypi//markdown_it_py\n"
    );
}

#[test]
fn a_check_maps_nothing() {
    let mut harness = Harness::new("wheel-imports-check");
    write_hubs(&mut harness, &[""]);
    harness.bazel_code = 1i32;
    harness.intended = Some(intended_witness_failed(
        "check",
        &format!("{UNRESOLVED}\"package\":\"app\",\"import\":\"markdown_it\"}}"),
    ));
    let (code, out, err) = harness.run(&["generate"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(build(&harness, "BUILD.bazel"), "");
}

#[test]
fn a_mapping_never_reaches_a_package_of_another_lock() {
    let mut harness = Harness::new("wheel-imports-nested");
    write_hubs(&mut harness, &["", "svc"]);
    harness.bazel_code = 1i32;
    harness.intended = Some(unresolved(&[
        ("app", "markdown_it"),
        ("svc/api", "markdown_it"),
        ("", "markdown_it"),
    ]));
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(build(&harness, "BUILD.bazel"), "", "{err}");
    assert_eq!(
        build(&harness, "app/BUILD.bazel"),
        "# gazelle:resolve python markdown_it @pypi//markdown_it_py\n"
    );
    assert_eq!(
        build(&harness, "svc/BUILD.bazel"),
        "# gazelle:resolve python markdown_it @svc//markdown_it_py\n"
    );
}

#[test]
fn an_unreadable_wheel_is_named_and_the_others_still_map() {
    let mut harness = Harness::new("wheel-imports-unread");
    write_hubs(&mut harness, &[""]);
    harness.write_source("google-auth.whl", "not a zip");
    harness.bazel_code = 1i32;
    harness.intended = Some(unresolved(&[
        ("app", "markdown_it"),
        ("app", "google.auth"),
    ]));
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("Python wheels not read"), "{err}");
    assert!(err.contains("google-auth: "), "{err}");
    assert_eq!(
        build(&harness, "BUILD.bazel"),
        "# gazelle:resolve python markdown_it @pypi//markdown_it_py\n"
    );
}

#[test]
fn wheels_are_listed_in_lock_order() {
    let wheels: Vec<_> = (0..40)
        .map(|at| (String::new(), Wheel::Url(at.to_string())))
        .collect();
    let read = |wheel: &Wheel| match *wheel {
        Wheel::Url(ref url) => Ok(vec![url.clone()]),
        Wheel::File(_) => Err("a file".to_owned()),
    };
    let wanted: Vec<_> = (0..40).map(|at| Ok(vec![at.to_string()])).collect();
    assert_eq!(read_all(&wheels, &read), Ok(wanted));
}

#[test]
fn modules_come_from_module_files_only() {
    for (file, wanted) in [
        ("yaml/__init__.py", Some(&["yaml"][..])),
        ("six.py", Some(&["six"])),
        ("a/b/c.py", Some(&["a", "a.b", "a.b.c"])),
        ("a/b-c/d.py", Some(&["a"])),
        ("__init__.py", None),
        (
            "_cffi_backend.cpython-313-x86_64-linux-gnu.so",
            Some(&["_cffi_backend"]),
        ),
        ("a-1.data/purelib/a/b.py", Some(&["a", "a.b"])),
        ("a-1.data/platlib/c.pyd", Some(&["c"])),
        ("a-1.data/scripts/run.py", None),
        ("a-1.dist-info/METADATA", None),
        ("yaml-stubs/__init__.pyi", None),
        ("tests/test_a.py", None),
        ("share/readme.txt", None),
        ("LICENSE", None),
    ] {
        assert_eq!(
            modules(file),
            wanted.map(|names| names.iter().map(ToString::to_string).collect()),
            "{file}"
        );
    }
}

#[test]
fn directives_go_after_the_ones_that_are_there() {
    let line = "# gazelle:resolve python a @pypi//b";
    let lines = BTreeSet::from([line.to_owned()]);
    for (old, wanted) in [
        ("", Some(format!("{line}\n"))),
        (
            "load(\"a\", \"b\")\n",
            Some(format!("{line}\n\nload(\"a\", \"b\")\n")),
        ),
        (
            "# Copyright\n\nload(\"a\", \"b\")\n",
            Some(format!("# Copyright\n\n{line}\n\nload(\"a\", \"b\")\n")),
        ),
        (
            "# gazelle:exclude x\n\nload(\"a\", \"b\")",
            Some(format!(
                "# gazelle:exclude x\n{line}\n\nload(\"a\", \"b\")\n"
            )),
        ),
        ("# gazelle:resolve python a @other//c\n", None),
    ] {
        assert_eq!(with_directives(old, &lines), wanted, "{old:?}");
    }
}
