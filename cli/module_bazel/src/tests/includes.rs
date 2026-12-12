use crate::ModuleFile;
use crate::include_rel;
use crate::load_with_includes;
use crate::load_with_includes_labeled;
use crate::rules_dx_repo_with;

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

fn missing(label: &str) -> Result<String, String> {
    Err(format!("workspace input {label}"))
}

#[test]
fn repo_name_comes_from_an_included_module_file() {
    let root = "module(name = \"consumer\")\ninclude(\"//deps:dx.MODULE.bazel\")\n";
    let read = |label: &str| match label {
        "//deps:dx.MODULE.bazel" => Ok(DX_DEP.to_owned()),
        _ => missing(label),
    };
    assert_eq!(rules_dx_repo_with(root, &read), "my_dx");
}

#[test]
fn root_bazel_dep_wins_over_an_included_one() {
    let root = format!("{DX_DEP}include(\"//deps:dx.MODULE.bazel\")\n");
    let read = |_: &str| Ok("bazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n".to_owned());
    assert_eq!(rules_dx_repo_with(&root, &read), "my_dx");
}

#[test]
fn nested_includes_are_followed() {
    let root = "module(name = \"consumer\")\ninclude(\"//deps:a.MODULE.bazel\")\n";
    let read = |label: &str| match label {
        "//deps:a.MODULE.bazel" => Ok("include(\"//deps:b.MODULE.bazel\")\n".to_owned()),
        "//deps:b.MODULE.bazel" => Ok(DX_DEP.to_owned()),
        _ => missing(label),
    };
    assert_eq!(rules_dx_repo_with(root, &read), "my_dx");
}

#[test]
fn unreadable_include_falls_back_to_the_root_file() {
    let root = format!("{DX_DEP}include(\"//deps:gone.MODULE.bazel\")\n");
    assert_eq!(rules_dx_repo_with(&root, &missing), "my_dx");
    let bare = "module(name = \"consumer\")\ninclude(\"//deps:gone.MODULE.bazel\")\n";
    assert_eq!(rules_dx_repo_with(bare, &missing), "rules_dx");
}

#[test]
fn included_repo_name_must_be_valid() {
    let root = "module(name = \"consumer\")\ninclude(\"//deps:dx.MODULE.bazel\")\n";
    let read = |_: &str| {
        Ok(
            "bazel_dep(name = \"rules_dx\", version = \"0.0.0\", repo_name = \"a//b\")\n"
                .to_owned(),
        )
    };
    assert_eq!(rules_dx_repo_with(root, &read), "rules_dx");
}
