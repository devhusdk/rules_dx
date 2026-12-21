#[cfg(test)]
mod tests {
    use dx_nested::{Case, compose};
    use dx_testing::Run;

    const USER_PATCHES: &str = "include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n";

    const PRIVATE: &str = "//deploy/private:defs.bzl";

    const PUBLIC: &str = "//deploy:defs.bzl";

    fn consumer() -> Case {
        let case = dx_testing::must(
            Case::consumer("private_bzl_visibility", USER_PATCHES),
            "create the consumer",
        );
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
    fn a_consumer_load_of_a_private_bzl_fails_and_its_public_defs_load() {
        let case = consumer();
        let public = load_from(&case, "public", PUBLIC);
        assert!(
            public.status.success(),
            "the public defs.bzl must load:\n{}",
            public.combined()
        );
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
