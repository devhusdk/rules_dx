"""Tests that a test built for a platform with a test runner starts through it, and is incompatible without one."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:failure_test.bzl", "failure_test_rule")
load("//core:platform_analysistest.bzl", "platform_target_test")
load("//core:platform_key.bzl", "strip_exe")
load("//core:resources.bzl", "dx_test_execution_info")
load("//core:test_runner.bzl", "DxTestRunnerInfo", "TEST_RUNNER_COMPATIBLE_WITH", "dx_test_runner_error")
load("//core:wrapper.bzl", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_test_forward_kwargs", "dx_wrap_test")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//core/testing:gate_test.bzl", "gate_probe", "gate_test_rule")

visibility("private")

def _fake_runner_impl(ctx):
    program = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.write(program, "", is_executable = True)
    descriptor = ctx.actions.declare_file(ctx.label.name + ".launch")
    ctx.actions.write(descriptor, "")
    return [platform_common.ToolchainInfo(test_runner = DxTestRunnerInfo(
        default_runfiles = ctx.runfiles(files = [program]),
        descriptor = descriptor,
        files_to_run = struct(executable = program),
        requirements = {"resources:fake_device:1": ""},
    ))]

_fake_runner = rule(implementation = _fake_runner_impl)

def _stub_test_impl(ctx):
    binary = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.write(binary, "", is_executable = True)
    return [DefaultInfo(executable = binary), testing.ExecutionInfo({"requires-fake-upstream": ""})]

_stub_test = rule(
    implementation = _stub_test_impl,
    test = True,
    attrs = {"srcs": attr.label_list(allow_files = True)},
)

_forward_test = dx_executable_forward_rule(
    dx_language_spec(what = "test_runner_subject", quality_specs = [("text", ["txt"])], allow_files = [".txt"]),
    "test",
    dx_forward_spec(),
)

_FAKE = "test_runner_fake"

_FAKE_RUNNER = {"//command_line_option:extra_toolchains": [str(Label("//core/tests:" + _FAKE + "_toolchain"))]}

_IOS = {"//command_line_option:platforms": [str(Label("@apple_support//platforms:ios_arm64"))]}

def _launched_check(env, target):
    binary = target.label.package + "/" + target.label.name
    launcher = "{}.launcher/{}".format(binary, target.label.name)
    executable = target[DefaultInfo].files_to_run.executable.short_path
    asserts.equals(env, launcher, strip_exe(executable))
    runfiles = [file.short_path for file in target[DefaultInfo].default_runfiles.files.to_list()]
    for path in [binary, executable, launcher + ".launch", target.label.package + "/" + _FAKE]:
        asserts.true(env, path in runfiles, "no {} in {}".format(path, runfiles))
    asserts.equals(env, env.ctx.workspace_name + "/" + binary, target[RunEnvironmentInfo].environment["DX_TEST_BINARY"])
    asserts.equals(env, {"requires-fake-upstream": "", "resources:cpu:2": "", "resources:fake_device:1": ""}, target[testing.ExecutionInfo].requirements)

_launched_test = platform_target_test(_launched_check, config_settings = _FAKE_RUNNER | {"//command_line_option:collect_code_coverage": False})

_shard_failure_test = failure_test_rule(_FAKE_RUNNER)

_coverage_failure_test = failure_test_rule(_FAKE_RUNNER | {"//command_line_option:collect_code_coverage": True})

_ios_gate_test = gate_test_rule(_IOS)

_ios_runner_gate_test = gate_test_rule(_IOS | _FAKE_RUNNER)

_other_os_gate_test = gate_test_rule({"//command_line_option:platforms": [str(Label("//tools/platforms:linux_riscv64"))]})

def test_runner_tests(name):
    """Declares iOS tests over a stub binary with a fake runner, and checks how they start, what they reject and where they are compatible."""
    _fake_runner(name = _FAKE, visibility = ["//core:__subpackages__"])
    native.toolchain(
        name = _FAKE + "_toolchain",
        # Why: the toolchain under test serves iOS test targets.
        target_compatible_with = ["@platforms//os:ios"],
        toolchain = ":" + _FAKE,
        toolchain_type = "@bazel_tools//tools/test:default_test_toolchain_type",
        visibility = ["//core:__subpackages__"],
    )
    for subject, kwargs in {"subject": {}, "sharded": {"shard_count": 2}}.items():
        dx_wrap_test(
            name = name + "_" + subject,
            upstream_rule = _stub_test,
            forward_rule = _forward_test,
            srcs = [],
            platforms = ["ios_sim_arm64"],
            tags = ["cpu:2", "manual"],
            **kwargs,
        )
    _launched_test(name = name + "_launched", size = "small", target_under_test = ":" + name + "_subject")
    _shard_failure_test(
        name = name + "_shard_failure",
        size = "small",
        expected_failure_substring = "cannot be sharded; remove shard_count",
        target_under_test = ":" + name + "_sharded",
    )
    _coverage_failure_test(
        name = name + "_coverage_failure",
        size = "small",
        expected_failure_substring = "collects no coverage",
        target_under_test = ":" + name + "_subject",
    )
    gate_probe(name = name + "_probe", gate = TEST_RUNNER_COMPATIBLE_WITH, tags = ["manual"])
    incompatible = [str(Label("@platforms//:incompatible"))]
    for gate, (gate_test, expected) in {
        "ios": (_ios_gate_test, incompatible),
        "ios_runner": (_ios_runner_gate_test, []),
        "other_os": (_other_os_gate_test, []),
    }.items():
        gate_test(
            name = name + "_gate_" + gate,
            size = "small",
            expected = expected,
            target_under_test = ":" + name + "_probe",
        )
    starlark_test(
        name = name + "_unit",
        size = "small",
        mode = "unit",
        checks = [
            expect_equal("one shard runs", dx_test_runner_error(1, False), ""),
            expect_equal(
                "a runner's requirements need no reservation of the test",
                [info.requirements for info in dx_test_execution_info([], {"resources:fake_device:1": ""})],
                [{"resources:fake_device:1": ""}],
            ),
            expect_equal(
                "only a test that names its platforms takes the gate",
                ["target_compatible_with" in dx_test_forward_kwargs(kwargs) for kwargs in [{"platforms": ["ios"]}, {}]],
                [True, False],
            ),
        ],
    )
    native.test_suite(name = name, tests = [":" + name + "_" + test for test in ["launched", "shard_failure", "coverage_failure", "gate_ios", "gate_ios_runner", "gate_other_os", "unit"]])
