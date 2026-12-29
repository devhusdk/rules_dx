#[cfg(test)]
mod tests {
    use dx_nested::{Case, PATH_MAPPING_STRATEGIES, compose::write_user_patches};

    const PYPROJECT: &str = include_str!("../python_version_pyproject.toml");

    const UV_LOCK: &str = include_str!("../python_version_uv.lock");

    const MODULE: &str = r#"
python = use_extension("@rules_dx//python:extensions.bzl", "python")
python.toolchain(python_version = "3.13")

uv = use_extension("@rules_dx//python:extensions.bzl", "uv")
uv.declare_hub(hub_name = "pypi")
uv.project(
    hub_name = "pypi",
    lock = "//:uv.lock",
    pyproject = "//:pyproject.toml",
)
use_repo(uv, "pypi")
"#;

    const BUILD: &str = r#"load("@rules_dx//python:defs.bzl", "python_test")

python_test(
    name = "version_test",
    srcs = ["version_test.py"],
    runner = "plain",
    dep_group = "python-version-consumer",
    deps = ["@pypi//pyyaml"],
)
"#;

    const VERSION_TEST: &str = "import sys

import yaml

assert sys.version_info[:2] == (3, 13), sys.version
assert yaml.__with_libyaml__, yaml.__file__
";

    #[test]
    fn a_consumer_that_selects_3_13_tests_on_it_with_3_13_wheels() {
        let case = Case::consumer("python_version", MODULE).expect("consumer");
        case.write("BUILD.bazel", BUILD);
        case.write("pyproject.toml", PYPROJECT);
        case.write("uv.lock", UV_LOCK);
        case.write("version_test.py", VERSION_TEST);
        let include = write_user_patches(case.root()).expect("user patches");
        assert!(!include.is_empty(), "no patches written");
        let run = case.bazel(&[
            "test",
            "--test_output=errors",
            &format!("--strategy=WhlInstall={PATH_MAPPING_STRATEGIES}"),
            "//:version_test",
        ]);
        assert!(run.status.success(), "{}", run.combined());
    }
}
