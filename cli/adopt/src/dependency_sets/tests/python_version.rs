use crate::dependency_sets::python_left_out;
use dx_test_scratch::{tempdir, write};

#[test]
fn a_project_that_leaves_out_the_selected_python_is_told_which_one_to_select() {
    let tagged = "python = use_extension(\"@rules_dx//python:extensions.bzl\", \"python\")\npython.toolchain(python_version = \"3.13\")\n";
    for (module, range, left_out) in [
        ("", ">=3.12", None),
        ("", ">=3.13", Some(("3.12", Some("3.13")))),
        ("", ">=4", Some(("3.12", None))),
        (tagged, ">=3.13", None),
        (tagged, "<3.13", Some(("3.13", Some("3.12")))),
    ] {
        let dir = tempdir("python_left_out");
        write(dir.path(), "MODULE.bazel", module).unwrap();
        write(
            dir.path(),
            "pyproject.toml",
            &format!("[project]\nname = \"app\"\nrequires-python = \"{range}\"\n"),
        )
        .unwrap();
        let found = python_left_out(dir.path(), "pyproject.toml").expect("read");
        let found = found.as_ref().map(|out| {
            let (minor, _) = out.python.rsplit_once('.').expect("full version");
            (minor, out.select)
        });
        assert_eq!(found, left_out, "{module} {range}");
    }
}
