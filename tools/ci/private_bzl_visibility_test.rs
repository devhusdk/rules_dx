#[cfg(test)]
mod tests {
    use consumer_network::prebuilt_guard_test::assert_reads_only_analysis_inputs;
    use dx_nested::{Case, compose};
    use dx_testing::Run;
    use std::path::Path;

    const USER_PATCHES: &str = "include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n";

    const PRIVATE: &str = "//deploy/private:defs.bzl";

    const PUBLIC: &str = "//deploy:defs.bzl";

    fn consumer(name: &str, rules: &Path) -> Case {
        let case = Case::consumer_at(name, rules, USER_PATCHES);
        let _include = dx_testing::must(
            compose::write_user_patches(case.root()),
            "write the rules_dx patches",
        );
        case
    }

    fn load_from(case: &Case, package: &str, bzl: &str) -> Run {
        case.write(
            format!("{package}/BUILD.bazel"),
            &format!("load(\"@rules_dx{bzl}\", \"DeployInfo\")\n"),
        );
        case.bazel(&[
            "query",
            "--color=no",
            "--curses=no",
            &format!("//{package}:all"),
        ])
    }

    #[test]
    fn every_extension_resolves_in_a_consumer_that_uses_no_language() {
        let rules = dx_testing::must(
            dx_testing::rules_dx_runfiles(),
            "find the rules_dx runfiles",
        );
        let case = consumer("every_extension", &rules);
        let resolved = case.bazel(&["mod", "deps", "--lockfile_mode=update"]);
        assert!(
            resolved.status.success(),
            "bazel mod deps:\n{}",
            resolved.combined()
        );
        assert_reads_only_analysis_inputs(&case, &rules);
    }

    #[test]
    fn a_consumer_load_of_a_private_bzl_fails_and_its_public_defs_load() {
        let rules = dx_testing::must(
            dx_testing::rules_dx_runfiles(),
            "find the rules_dx runfiles",
        );
        let case = consumer("private_bzl_visibility", &rules);
        let public = load_from(&case, "public", PUBLIC);
        assert!(
            public.status.success(),
            "the public defs.bzl must load:\n{}",
            public.combined()
        );
        assert_reads_only_analysis_inputs(&case, &rules);
        let private = load_from(&case, "outside", PRIVATE);
        let output = private.combined();
        assert!(
            !private.status.success(),
            "the private load must fail:\n{output}"
        );
        let refused = format!("{PRIVATE} is not visible for loading from package //outside.");
        assert!(output.contains(&refused), "no `{refused}`:\n{output}");
    }
}
