"""Unit and analysis tests for the deploy boundary."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//cli/launcher:defs.bzl", "native_launch_descriptor_path")
load("//core:platform_key.bzl", "strip_exe")
load("//core/testing:defs.bzl", "starlark_test", "target_test")

visibility(["//deploy/tests/fixtures/pub_package"])

def deploy_observations(label, app = "", artifacts = [], build_mode = "release", files = ["deploy_tool"]):
    """Renders the expected analysis observations for one deployment subject."""
    fields = {
        "app": app,
        "artifacts": ",".join(artifacts),
        "build_mode": build_mode,
    }
    lines = ["subject " + label] + ["file " + file for file in sorted(files)]
    for key in sorted(fields.keys()):
        lines.append("field " + key + "=" + fields[key])
    return "\n".join(lines)

def deploy_analysis_test(name, subject, app = "", artifacts = [], build_mode = "release", file = None):
    """Checks the DeployInfo one deployment subject in this package exposes."""
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = [":" + subject],
        expected_observations = deploy_observations(
            "//" + native.package_name() + ":" + subject,
            app = app,
            artifacts = artifacts,
            build_mode = build_mode,
            files = [file or "deploy_tool"] + ([subject + ".spdx.json"] if artifacts and not file else []),
        ),
    )

def _deploy_environment(name):
    return {
        "DX_DEPLOY_CONFIG": "_main/deploy/private/%s_config.deploy.json" % name,
        "DX_DEPLOY_SBOM": "_main/deploy/private/%s.sbom/%s.spdx.json" % (name, name),
    }

def _config_env_test_impl(env, target):
    asserts.true(env, RunEnvironmentInfo in target, "a configured deployment must set its run environment")
    if RunEnvironmentInfo in target:
        asserts.equals(
            env,
            _deploy_environment("release_demo"),
            target[RunEnvironmentInfo].environment,
        )
    exe = target[DefaultInfo].files_to_run.executable
    asserts.equals(env, "deploy_tool", strip_exe(exe.basename), "a deployment keeps the name of its deploy tool")
    runfiles = [f.short_path for f in target[DefaultInfo].default_runfiles.files.to_list()]
    asserts.true(
        env,
        native_launch_descriptor_path(exe.short_path) in runfiles,
        "the deploy tool must find its launch descriptor beside the deployment's executable",
    )
    asserts.true(
        env,
        "deploy/private/release_demo_config.deploy.json" in runfiles,
        "the config must ship in the deployment runfiles",
    )

_config_env_test = target_test(_config_env_test_impl)

def _no_config_env_test_impl(env, target):
    asserts.false(env, RunEnvironmentInfo in target, "a deployment without config sets no run environment")

_no_config_env_test = target_test(_no_config_env_test_impl)

def deploy_config_tests(name):
    """Checks that deployment exposes its config through DX_DEPLOY_CONFIG."""
    _config_env_test(
        name = name + "_env",
        size = "small",
        target_under_test = ":release_demo",
    )
    _no_config_env_test(
        name = name + "_none",
        size = "small",
        target_under_test = ":deploy_default",
    )
    native.test_suite(
        name = name,
        tests = [name + "_env", name + "_none"],
    )

def _config_runfiles_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.true(env, RunEnvironmentInfo in target, "a configured deployment must set its run environment")
    if RunEnvironmentInfo in target:
        asserts.equals(
            env,
            _deploy_environment(ctx.attr.demo),
            target[RunEnvironmentInfo].environment,
        )
    runfiles = [f.short_path for f in target[DefaultInfo].default_runfiles.files.to_list()]
    for pin in ctx.attr.pins:
        asserts.true(
            env,
            len([p for p in runfiles if p.endswith("/" + pin)]) > 0,
            "the pinned artifact " + pin + " must ship in the runfiles: " + ", ".join(runfiles),
        )
    return analysistest.end(env)

_config_runfiles_test = analysistest.make(
    _config_runfiles_test_impl,
    attrs = {
        "demo": attr.string(mandatory = True),
        "pins": attr.string_list(mandatory = True),
    },
)

def config_runfiles_tests(name, demos):
    """Checks that each demo deployment names its config and ships its pinned artifacts."""
    tests = []
    for demo, pins in demos.items():
        test = name + "_" + demo.replace(".", "_")
        _config_runfiles_test(
            name = test,
            size = "small",
            target_under_test = ":" + demo,
            demo = demo,
            pins = pins,
        )
        tests.append(test)
    native.test_suite(
        name = name,
        tests = tests,
    )
