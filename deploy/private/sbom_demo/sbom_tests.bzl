"""Analysis tests: a deployment needs a sbom target, and sbom needs a pnpm lock."""

load("//core:failure_test.bzl", "failure_test")
load("//deploy/private:config.bzl", "DEPLOY_TOOL")
load("//deploy/private:deployment.bzl", "deployment")
load("//deploy/private:sbom.bzl", "sbom")

visibility("private")

def plain_file_sbom_tests(name):
    """Declares a deployment whose sbom is a plain file and the test that expects it to fail."""
    deployment(
        name = name + "_target",
        sbom = "app.rs",
        config = ":app_wheel_config",
        deploy = DEPLOY_TOOL,
        build_mode = "release",
        tags = ["manual"],
    )
    failure_test(
        name = name,
        size = "small",
        target = ":" + name + "_target",
        expected_failure_substring = "is misplaced here",
    )

def foreign_lock_sbom_tests(name):
    """Declares a sbom whose pnpm_lock is another lock and the test that expects it to fail."""
    sbom(
        name = name + "_target",
        artifact = ":app",
        pnpm_lock = "//deploy/private/pypi_attestations:uv.lock",
        tags = ["manual"],
    )
    failure_test(
        name = name,
        size = "small",
        target = ":" + name + "_target",
        expected_failure_substring = "//deploy/private/sbom_demo:%s_target: pnpm_lock is deploy/private/pypi_attestations/uv.lock, but sbom reads only pnpm-lock.yaml" % name,
    )
