"""Analysis check of the launcher behind `dx run` on a simulator app."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//apple/private/ios:cell.bzl", "SIMULATOR_RUN_ATTRS", "simulator_run_info")
load("//core/testing:defs.bzl", "target_test")
load("//tools/testing:analysis_actions.bzl", "runtime_launcher_test")

visibility("private")

def _app_impl(ctx):
    archive = ctx.actions.declare_file(ctx.label.name + ".ipa")
    ctx.actions.write(archive, "")
    return [simulator_run_info(ctx, "com.example.ledger", archive, depset([archive]))]

_app = rule(
    implementation = _app_impl,
    doc = "A stub simulator app.",
    attrs = SIMULATOR_RUN_ATTRS,
    executable = True,
    fragments = ["apple"],
)

def _outputs_impl(env, target):
    info = target[DefaultInfo]
    archives = [file for file in info.files.to_list()]
    asserts.equals(env, ["ipa"], [file.extension for file in archives])
    asserts.true(env, archives[0] in info.default_runfiles.files.to_list(), "the launcher carries the app it installs")

_outputs_test = target_test(_outputs_impl)

def simulator_run_tests(name):
    """Declares the checks of the simulator app launcher."""
    _app(name = name + "_app", tags = ["manual"])
    runtime_launcher_test(
        name = name + "_launcher_test",
        size = "small",
        lines = [
            "arg=simctl",
            "arg=--bundle-id=com.example.ledger",
            "arg=--app",
            "path=_main/apple/tests/{}_app.ipa".format(name),
        ],
        target_under_test = ":" + name + "_app",
        tool = "apple_ops",
    )
    _outputs_test(name = name + "_outputs_test", size = "small", target_under_test = ":" + name + "_app")
