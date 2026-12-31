"""Analysis check of which simulator an app test runs in and what it reserves."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_apple//apple:providers.bzl", "AppleDeviceTestRunnerInfo", "AppleTestRunnerInfo", "apple_provider")
load("//apple/private/ios:app.bzl", "test_action_runner")
load("//apple/private/ios:simulator.bzl", "test_simulator")
load("//core:platform_analysistest.bzl", "platform_analysistest")

visibility("private")

_HOOKS = ["claim_test_simulator", "create_test_simulator", "delete_test_simulator", "release_test_simulator"]

def _hooks_runner_impl(ctx):
    runfiles = ctx.runfiles().merge_all([hook[DefaultInfo].default_runfiles for hook in [ctx.attr.create, ctx.attr.clean_up]])
    return [
        DefaultInfo(runfiles = runfiles),
        apple_provider.make_apple_test_runner_info(
            execution_environment = {},
            execution_requirements = {"requires-darwin": ""},
            test_environment = {},
            test_runner_template = ctx.file.template,
        ),
        AppleDeviceTestRunnerInfo(device_type = ctx.attr.device_type, os_version = "18.5"),
    ]

_hooks_runner = rule(
    implementation = _hooks_runner_impl,
    doc = "Stands in for ios_xctestrun_runner, whose toolchain needs a macOS host.",
    attrs = {
        "clean_up": attr.label(cfg = "exec", mandatory = True),
        "create": attr.label(cfg = "exec", mandatory = True),
        "device_type": attr.string(mandatory = True),
        "template": attr.label(allow_single_file = True, mandatory = True),
    },
)

def _runner_impl(ctx):
    env = analysistest.begin(ctx)
    runner = analysistest.target_under_test(env)
    names = [file.basename for file in runner[DefaultInfo].default_runfiles.files.to_list()]
    asserts.equals(env, ctx.attr.hooks, [hook for hook in _HOOKS if hook in names])
    requirements = runner[AppleTestRunnerInfo].execution_requirements
    asserts.equals(env, ctx.attr.reserved, "resources:ios_simulator:1" in requirements)
    asserts.true(env, "requires-darwin" in requirements and "resources:cpu:2" in requirements, str(requirements))
    scripts = [action for action in analysistest.target_actions(env) if action.mnemonic == "TemplateExpand"]
    asserts.equals(env, [runner[AppleTestRunnerInfo].test_runner_template], [file for script in scripts for file in script.outputs.to_list()])
    locks = [item for item in scripts[0].substitutions.items() if "--lock-file" in item[1]]
    asserts.equals(env, 1 if ctx.attr.reserved else 0, len(locks))
    for create_hook, locked in locks:
        lock, opened, hook = locked.split("\n")
        asserts.true(env, lock.startswith("  simulator_lock=\"$(SIMULATOR_DEVICE_TYPE=\"iPhone 16\" SIMULATOR_OS_VERSION=\"18.5\" ") and lock.endswith("/claim_test_simulator\" --lock-file)\""), lock)
        asserts.equals(env, "  exec 9>>\"$simulator_lock\"", opened)
        asserts.equals(env, create_hook, hook)
    return analysistest.end(env)

def _runner_test(runtime):
    return platform_analysistest(
        _runner_impl,
        attrs = {
            "hooks": attr.string_list(doc = "The simulator hooks the runner carries, sorted."),
            "reserved": attr.bool(doc = "Whether the test reserves the declared simulator."),
        },
        config_settings = {
            str(Label("//apple:simulator_runtime")): runtime,
            "//command_line_option:platforms": [str(Label("@apple_support//platforms:ios_sim_arm64"))],
            "//command_line_option:xcode_version_config": str(Label("//apple/private/provisioning:managed_xcodes")),
        },
    )

_undeclared_test = _runner_test("")
_declared_test = _runner_test("18.5")
_other_runtime_test = _runner_test("17.5")

def app_runner_tests(name, template):
    """Asserts an app test runs in the declared simulator, and reserves it, only when the runtime and the device are its own."""
    own = ["create_test_simulator", "delete_test_simulator"]
    shared = ["claim_test_simulator", "release_test_simulator"]
    tests = []
    for case, device_type, test, hooks in [
        ("undeclared", "iPhone 16", _undeclared_test, own),
        ("declared", "iPhone 16", _declared_test, shared),
        ("other_runtime", "iPhone 16", _other_runtime_test, own),
        ("other_device", "iPad (A16)", _declared_test, own),
    ]:
        subject = "{}_{}".format(name, case)
        simulator = test_simulator(subject + "_simulator", device_type, "18.5")
        _hooks_runner(
            name = subject + "_hooks",
            clean_up = simulator.clean_up,
            create = simulator.create,
            device_type = device_type,
            tags = ["manual"],
            template = template,
        )
        test_action_runner(
            name = subject + "_runner",
            claim_simulator = simulator.claim,
            runner = subject + "_hooks",
            tags = ["manual"],
            test_resources = ["resources:cpu:2"],
        )
        test(
            name = subject + "_test",
            size = "small",
            hooks = hooks,
            reserved = hooks == shared,
            target_under_test = subject + "_runner",
        )
        tests.append(subject + "_test")
    native.test_suite(name = name, tests = tests)
