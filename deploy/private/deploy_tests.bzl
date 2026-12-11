"""Unit and analysis tests for the deploy boundary."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_key.bzl", "strip_exe")
load("//core/private/testing:defs.bzl", "starlark_test")

def deploy_observations(label, app = "", artifacts = [], build_mode = "release", file = "deploy_tool"):
    """Renders the expected analysis observations for one deployment subject."""
    fields = {
        "app": app,
        "artifacts": ",".join(artifacts),
        "build_mode": build_mode,
    }
    lines = ["subject " + label, "file " + file]
    for key in sorted(fields.keys()):
        lines.append("field " + key + "=" + fields[key])
    lines.append("aspect_field aspect_seen=True")
    lines.append("aspect_field field_count=" + str(len(fields)))
    lines.append("aspect_field has_subject=True")
    lines.append("aspect_field subject_label=" + label)
    lines.append("aspect_field transitive_count=0")
    return "\n".join(lines)

def deploy_analysis_test(name, subject, app = "", artifacts = [], build_mode = "release", file = "deploy_tool"):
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
            file = file,
        ),
    )

_RELEASE_DEMO_CONFIG = "_main/deploy/private/release_demo_config.deploy.json"

def _config_env_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.true(env, RunEnvironmentInfo in target, "a configured deployment must set its run environment")
    if RunEnvironmentInfo in target:
        asserts.equals(
            env,
            {"DX_DEPLOY_CONFIG": _RELEASE_DEMO_CONFIG},
            target[RunEnvironmentInfo].environment,
        )
    exe = target[DefaultInfo].files_to_run.executable
    asserts.equals(env, "deploy_tool", strip_exe(exe.basename), "a deployment runs dx under the deploy_tool name")
    runfiles = [f.short_path for f in target[DefaultInfo].default_runfiles.files.to_list()]
    asserts.true(
        env,
        "deploy/private/release_demo_config.deploy.json" in runfiles,
        "the config must ship in the deployment runfiles",
    )
    return analysistest.end(env)

_config_env_test = analysistest.make(_config_env_test_impl)

def _no_config_env_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.false(env, RunEnvironmentInfo in target, "a deployment without config sets no run environment")
    return analysistest.end(env)

_no_config_env_test = analysistest.make(_no_config_env_test_impl)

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
    want = "_main/deploy/private/" + ctx.attr.config_name + ".deploy.json"
    asserts.true(env, RunEnvironmentInfo in target, "a configured deployment must set its run environment")
    if RunEnvironmentInfo in target:
        asserts.equals(
            env,
            {"DX_DEPLOY_CONFIG": want},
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
        "config_name": attr.string(mandatory = True),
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
            config_name = demo + "_config",
            pins = pins,
        )
        tests.append(test)
    native.test_suite(
        name = name,
        tests = tests,
    )
