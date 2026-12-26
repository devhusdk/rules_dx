use crate::ModuleFile;
use crate::include_rel;
use crate::load_with_includes;
use crate::load_with_includes_labeled;
use crate::rules_dx_repo;
use crate::rules_dx_repo_with;
use crate::workspace_label;
use dx_error::{DxError, Location};
use dx_test_scratch::{tempdir, write};
use std::fs;

#[test]
fn an_include_label_resolves_under_the_module_dir() {
    assert_eq!(
        include_rel("", "//:deps.MODULE.bazel").as_deref(),
        Ok("deps.MODULE.bazel")
    );
    assert_eq!(
        include_rel("sub", "//bazel:deps.MODULE.bazel").as_deref(),
        Ok("sub/bazel/deps.MODULE.bazel")
    );
    assert_eq!(
        include_rel("", "//a/b:c/d.MODULE.bazel").as_deref(),
        Ok("a/b/c/d.MODULE.bazel")
    );
}

#[test]
fn an_include_outside_the_workspace_is_rejected() {
    for label in [
        "//:/etc/passwd.MODULE.bazel",
        "///etc:passwd.MODULE.bazel",
        "//:C:/x.MODULE.bazel",
        "//:..\\x.MODULE.bazel",
        "//a//b:x.MODULE.bazel",
        "//:./x.MODULE.bazel",
        "//..:x.MODULE.bazel",
        "//:",
        "//a/:x.MODULE.bazel",
        "//etc/passwd.MODULE.bazel",
    ] {
        let error = include_rel("", label).expect_err(label);
        assert!(
            error.contains("leaves the workspace") || error.contains("is not //package:file"),
            "{label}: {error}"
        );
    }
}

#[test]
fn an_include_must_name_a_module_file() {
    for label in [
        "//:deps.bzl",
        "//:.hidden.MODULE.bazel",
        "//a:b/.x.MODULE.bazel",
    ] {
        let error = include_rel("", label).expect_err(label);
        assert!(
            error == format!("include {label} must name a .MODULE.bazel file"),
            "{label}: {error}"
        );
    }
}

#[test]
fn an_include_of_a_repo_label_is_rejected() {
    for label in [
        "@//:deps.MODULE.bazel",
        "@@//:deps.MODULE.bazel",
        "@foo//:deps.MODULE.bazel",
    ] {
        let error = include_rel("", label).expect_err(label);
        assert!(
            error.contains(label) && error.contains("Bazel accepts only // labels in include"),
            "{label}: {error}"
        );
    }
}

#[test]
fn nested_includes_load_in_order() {
    let read = |label: &str| -> Result<String, String> {
        Ok(match label {
            "//:a.MODULE.bazel" => "include(\"//:b.MODULE.bazel\")\nmodule(name = \"a\")\n",
            "//:b.MODULE.bazel" => "module(name = \"b\")\n",
            other => panic!("read {other}"),
        }
        .to_owned())
    };
    let files = load_with_includes("include(\"//:a.MODULE.bazel\")\n", &read).expect("loads");
    assert_eq!(files.len(), 3);
    let modules = files
        .iter()
        .flat_map(ModuleFile::calls)
        .filter(|ch| ch.name == "module");
    assert_eq!(modules.count(), 2);
}

#[test]
fn a_problem_points_at_the_file_that_holds_it() {
    let read = |label: &str| -> Result<String, DxError> {
        Ok(match label {
            "//deps:broken.MODULE.bazel" => "\n\nbazel_dep(name = \"a\",,)\n",
            "//deps:computed.MODULE.bazel" => "x = 1\ninclude(x)\n",
            "//deps:again.MODULE.bazel" => "\ninclude(\"//deps:again.MODULE.bazel\")\n",
            other => panic!("read {other}"),
        }
        .to_owned())
    };
    for (root, file, line) in [
        ("\nbazel_dep(name = \"a\",,)\n", "MODULE.bazel", 2),
        ("\ninclude(x)\n", "MODULE.bazel", 2),
        ("include(\"//deps:broken\")\n", "MODULE.bazel", 1),
        (
            "include(\"//deps:broken.MODULE.bazel\")\n",
            "deps/broken.MODULE.bazel",
            3,
        ),
        (
            "include(\"//deps:computed.MODULE.bazel\")\n",
            "deps/computed.MODULE.bazel",
            2,
        ),
        (
            "include(\"//deps:again.MODULE.bazel\")\n",
            "deps/again.MODULE.bazel",
            2,
        ),
    ] {
        let error = load_with_includes(root, &read)
            .expect_err("fails")
            .into_error(|problem| problem);
        assert_eq!(
            error.location(),
            Some(&Location::new(file).with_line(Some(line))),
            "{root}"
        );
    }
}

#[test]
fn an_included_parse_error_names_the_label_and_the_root_does_not() {
    let read = |_: &str| -> Result<String, String> { Ok("bazel_dep(".to_owned()) };
    let error = load_with_includes("include(\"//:a.MODULE.bazel\")\n", &read)
        .expect_err("fails")
        .to_string();
    assert!(error.starts_with("//:a.MODULE.bazel: "), "{error}");
    let root = load_with_includes("bazel_dep(", &read)
        .expect_err("fails")
        .to_string();
    assert!(!root.contains("a.MODULE.bazel"), "{root}");
}

#[test]
fn repeated_and_repo_includes_fail_before_reading() {
    let read = |label: &str| -> Result<String, String> { panic!("read {label}") };
    let error = load_with_includes("include(\"@//:deps.MODULE.bazel\")\n", &read)
        .expect_err("fails")
        .to_string();
    assert!(
        error.contains("include @//:deps.MODULE.bazel is not a //package:file label")
            && error.contains("MODULE.bazel line 1"),
        "{error}"
    );
}

#[test]
fn labeled_loader_pairs_files_with_include_labels() {
    let read = |label: &str| -> Result<String, String> {
        match label {
            "//:a.MODULE.bazel" => Ok("include(\"//:b.MODULE.bazel\")\n".to_owned()),
            "//:b.MODULE.bazel" => Ok("bazel_dep(name = \"x\", version = \"1\")\n".to_owned()),
            other => Err(other.to_owned()),
        }
    };
    let files =
        load_with_includes_labeled("include(\"//:a.MODULE.bazel\")\n", &read).expect("loads");
    let labels: Vec<Option<&str>> = files
        .iter()
        .map(|entry| {
            let line_value = &entry.0;
            line_value.as_deref()
        })
        .collect();
    assert_eq!(
        labels,
        [None, Some("//:a.MODULE.bazel"), Some("//:b.MODULE.bazel")]
    );
}

const DX_DEP: &str = "bazel_dep(name = \"rules_dx\", version = \"0.0.0\", repo_name = \"my_dx\")\n";

fn missing(label: &str) -> Result<String, DxError> {
    Err(DxError::failure(format!("workspace input {label}")))
}

#[test]
fn repo_name_comes_from_an_included_module_file() {
    let root = "module(name = \"consumer\")\ninclude(\"//deps:dx.MODULE.bazel\")\n";
    let read = |label: &str| match label {
        "//deps:dx.MODULE.bazel" => Ok(DX_DEP.to_owned()),
        _ => missing(label),
    };
    assert_eq!(rules_dx_repo_with(root, &read).as_deref(), Ok("my_dx"));
}

#[test]
fn root_bazel_dep_wins_over_an_included_one() {
    let root = format!("{DX_DEP}include(\"//deps:dx.MODULE.bazel\")\n");
    let read = |_: &str| Ok("bazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n".to_owned());
    assert_eq!(rules_dx_repo_with(&root, &read).as_deref(), Ok("my_dx"));
}

#[test]
fn nested_includes_are_followed() {
    let root = "module(name = \"consumer\")\ninclude(\"//deps:a.MODULE.bazel\")\n";
    let read = |label: &str| match label {
        "//deps:a.MODULE.bazel" => Ok("include(\"//deps:b.MODULE.bazel\")\n".to_owned()),
        "//deps:b.MODULE.bazel" => Ok(DX_DEP.to_owned()),
        _ => missing(label),
    };
    assert_eq!(rules_dx_repo_with(root, &read).as_deref(), Ok("my_dx"));
}

#[test]
fn an_unreadable_include_matters_only_if_the_root_file_does_not_name_rules_dx() {
    let root = format!("{DX_DEP}include(\"//deps:gone.MODULE.bazel\")\n");
    assert_eq!(rules_dx_repo_with(&root, &missing).as_deref(), Ok("my_dx"));
    let bare = "module(name = \"consumer\")\ninclude(\"//deps:gone.MODULE.bazel\")\n";
    assert_eq!(
        rules_dx_repo_with(bare, &missing),
        missing("//deps:gone.MODULE.bazel")
    );
}

type RepoCase<'input> = (
    &'input str,
    Option<&'input [u8]>,
    Option<&'input [u8]>,
    &'input str,
);

#[test]
fn the_repo_name_survives_odd_bytes_and_absent_files() {
    let include = "include(\"//deps:dx.MODULE.bazel\")\n";
    let latin1 = [b"# caf\xe9\n".as_slice(), DX_DEP.as_bytes()].concat();
    let bom = ["\u{feff}", DX_DEP].concat();
    let cases: [RepoCase<'_>; 7] = [
        ("no MODULE.bazel", None, None, "rules_dx"),
        ("plain", Some(DX_DEP.as_bytes()), None, "my_dx"),
        ("not UTF-8", Some(&latin1), None, "my_dx"),
        ("byte order mark", Some(bom.as_bytes()), None, "my_dx"),
        (
            "include that is not UTF-8",
            Some(include.as_bytes()),
            Some(&latin1),
            "my_dx",
        ),
        (
            "include with a byte order mark",
            Some(include.as_bytes()),
            Some(bom.as_bytes()),
            "my_dx",
        ),
        ("absent include", Some(include.as_bytes()), None, "rules_dx"),
    ];
    for (case, module, included, want) in cases {
        let scratch = tempdir("module-repo-");
        let root = scratch.path();
        fs::create_dir_all(root.join("deps")).expect(case);
        for (name, content) in [("MODULE.bazel", module), ("deps/dx.MODULE.bazel", included)] {
            if let Some(bytes) = content {
                fs::write(root.join(name), bytes).expect(case);
            }
        }
        assert_eq!(rules_dx_repo(root).expect(case), want, "{case}");
    }
}

#[test]
fn a_module_file_that_cannot_be_read_is_an_error_with_its_path() {
    let scratch = tempdir("module-repo-");
    let root = scratch.path();
    let include = root.join("deps/dx.MODULE.bazel");
    fs::create_dir_all(&include).expect("a directory as the include");
    write(
        root,
        "MODULE.bazel",
        "include(\"//deps:dx.MODULE.bazel\")\n",
    )
    .expect("module");
    let include_error = rules_dx_repo(root).expect_err("unreadable include");
    assert_eq!(
        include_error.location(),
        Some(&Location::new("deps/dx.MODULE.bazel"))
    );

    let nested = root.join("nested");
    let module = nested.join("MODULE.bazel");
    fs::create_dir_all(&module).expect("a directory as the module file");
    let module_error = rules_dx_repo(&nested).expect_err("unreadable module file");
    assert_eq!(
        module_error.location(),
        Some(&Location::new("MODULE.bazel"))
    );
}

#[test]
fn the_rules_dx_name_is_read_or_an_error_and_never_guessed() {
    let include = "include(\"//deps:dx.MODULE.bazel\")
";
    let dep = |rest: &str| {
        format!(
            "bazel_dep(name = \"rules_dx\"{rest})
"
        )
    };
    let root = "MODULE.bazel";
    let included = "deps/dx.MODULE.bazel";
    let found = |repo: &'static str| Ok(repo);
    for (module, deps, want) in [
        (String::new(), "", found("rules_dx")),
        (
            "module(name = \"consumer\")
"
            .to_owned(),
            "",
            found("rules_dx"),
        ),
        (
            "module(name = \"other\", repo_name = \"rules_dx\")
"
            .to_owned(),
            "",
            found("rules_dx"),
        ),
        (
            "module(name = \"rules_dx\")
"
            .to_owned(),
            "",
            found("rules_dx"),
        ),
        (
            "module(name = \"rules_dx\", repo_name = \"dx\")
"
            .to_owned(),
            "",
            found("dx"),
        ),
        (dep(", repo_name = \"\""), "", found("rules_dx")),
        (dep(", repo_name = \"dx\""), "", found("dx")),
        (
            format!(
                "bazel_dep(name = NAME)
{}",
                dep(", repo_name = \"dx\"")
            ),
            "",
            found("dx"),
        ),
        (
            "bazel_dep(
"
            .to_owned(),
            "",
            Err((root, 2)),
        ),
        (
            "
bazel_dep(name = NAME)
"
            .to_owned(),
            "",
            Err((root, 2)),
        ),
        (dep(", repo_name = NAME"), "", Err((root, 1))),
        (dep(", repo_name = None"), "", Err((root, 1))),
        (dep(", **ARGS"), "", Err((root, 1))),
        (dep(", repo_name = \"a//b\""), "", Err((root, 1))),
        (dep(", repo_name = \"my dx\""), "", Err((root, 1))),
        (dep(", repo_name = \"1dx\""), "", Err((root, 1))),
        (dep(", repo_name = \"@dx\""), "", Err((root, 1))),
        (
            include.to_owned(),
            "
bazel_dep(name = \"rules_dx\", repo_name = NAME)
",
            Err((included, 2)),
        ),
        (
            include.to_owned(),
            "
bazel_dep(name = \"rules_dx\", repo_name = None)
",
            Err((included, 2)),
        ),
        (
            include.to_owned(),
            "
bazel_dep(name = )
",
            Err((included, 2)),
        ),
    ] {
        let read = |_: &str| Ok(deps.to_owned());
        let repo = rules_dx_repo_with(&module, &read);
        assert_eq!(
            repo.as_deref().map_err(|error| error.location().cloned()),
            want.map_err(|(file, line)| Some(Location::new(file).with_line(Some(line)))),
            "{module}{deps}"
        );
    }
}

#[test]
fn every_file_knows_the_names_that_any_file_gives_a_module() {
    let hub = "h = use_extension(\"@dx//terraform:extensions.bzl\", \"terraform\")
m = use_extension(\"@jvm//:extensions.bzl\", \"maven\")
";
    let deps = "bazel_dep(name = \"rules_dx\", repo_name = \"dx\")
bazel_dep(name = \"rules_jvm_external\", repo_name = \"jvm\")
";
    let include = "include(\"//:more.MODULE.bazel\")
";
    for (root, included, holder) in [
        (format!("{include}{deps}"), hub, 1_usize),
        (format!("{include}{hub}"), deps, 0_usize),
    ] {
        let read = |_: &str| -> Result<String, DxError> { Ok(included.to_owned()) };
        let files = load_with_includes(&root, &read).expect("loads");
        let found: Vec<(usize, usize)> = files
            .iter()
            .map(|file| {
                (
                    file.hub_bindings("@rules_dx//terraform:extensions.bzl", "terraform")
                        .len(),
                    file.maven_proxies().len(),
                )
            })
            .collect();
        let mut want = [(0_usize, 0_usize); 2];
        want[holder] = (1, 1);
        assert_eq!(found, want, "{root}");
    }
}

#[test]
fn a_label_takes_the_name_the_workspace_gives_rules_dx() {
    const LABEL: &str = "@rules_dx//python:interpreter";
    let dep = |rest: &str| format!("bazel_dep(name = \"rules_dx\", version = \"1.0.0\"{rest})\n");
    let include = "include(\"//:deps.MODULE.bazel\")\n";
    for (module, included, want) in [
        (None, None, LABEL),
        (Some(dep("")), None, LABEL),
        (
            Some(dep(", repo_name = \"dx\"")),
            None,
            "@dx//python:interpreter",
        ),
        (
            Some(include.to_owned()),
            Some(dep(", repo_name = \"dx\"")),
            "@dx//python:interpreter",
        ),
    ] {
        let dir = tempdir("workspace_label");
        if let Some(text) = &module {
            write(dir.path(), "MODULE.bazel", text).expect("module");
        }
        if let Some(text) = &included {
            write(dir.path(), "deps.MODULE.bazel", text).expect("include");
        }
        assert_eq!(
            workspace_label(dir.path(), LABEL).as_deref(),
            Ok(want),
            "{module:?} {included:?}"
        );
    }
}

#[test]
fn a_module_file_that_cannot_be_read_gives_no_label() {
    let dir = tempdir("workspace_label_unreadable");
    fs::create_dir_all(dir.path().join("MODULE.bazel")).expect("dir");
    let error = workspace_label(dir.path(), "@rules_dx//cli").expect_err("a folder is no file");
    assert_eq!(error.location(), Some(&Location::new("MODULE.bazel")));
}
