"""Analysis tests for the supported and unsupported target cells."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:failure_test.bzl", "failure_test_rule")
load("//core:platform_analysistest.bzl", "platform_analysistest")

def _action_impl(ctx):
    env = analysistest.begin(ctx)
    action = [a for a in analysistest.target_actions(env) if a.mnemonic == "DxAppImage"][0]
    asserts.equals(env, None, action.env.get("PATH"))
    asserts.equals(env, "C", action.env.get("LC_ALL"))
    asserts.true(env, "appimage_packer" in action.argv, str(action.argv))
    asserts.true(env, ctx.attr.arch in action.argv, "arch " + ctx.attr.arch + " missing from " + str(action.argv))
    runtimes = [f.basename for f in action.inputs.to_list() if f.basename.startswith("runtime-")]
    asserts.equals(env, ["runtime-" + ctx.attr.arch], runtimes)
    return analysistest.end(env)

def _make_action_test(platform):
    return platform_analysistest(
        _action_impl,
        attrs = {"arch": attr.string(mandatory = True)},
        config_settings = {"//command_line_option:platforms": str(Label(platform))},
    )

def _data_paths_impl(ctx):
    env = analysistest.begin(ctx)
    action = [a for a in analysistest.target_actions(env) if a.mnemonic == "DxAppImage"][0]
    paths = sorted([arg.split(":")[1] for arg in action.argv if arg.startswith("data:")])
    asserts.equals(env, ctx.attr.expected, paths)
    return analysistest.end(env)

data_paths_test = platform_analysistest(
    _data_paths_impl,
    attrs = {"expected": attr.string_list(mandatory = True)},
    config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:linux_x86_64"))},
)

def _dedup_impl(ctx):
    """Checks that each duplicated lib, notice and data file reaches the packer once."""
    env = analysistest.begin(ctx)
    action = [a for a in analysistest.target_actions(env) if a.mnemonic == "DxAppImage"][0]
    for kind in ["lib:", "notice:", "data:"]:
        entries = [arg for arg in action.argv if arg.startswith(kind)]
        asserts.equals(env, 1, len(entries), kind + " entries " + str(entries))
    return analysistest.end(env)

dedup_action_test = platform_analysistest(
    _dedup_impl,
    config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:linux_x86_64"))},
)

unsupported_cpu_test = failure_test_rule({"//command_line_option:platforms": str(Label("//tools/platforms:linux_riscv64"))})

arm64_action_test = _make_action_test("//tools/platforms:linux_arm64")

x86_64_action_test = _make_action_test("//tools/platforms:linux_x86_64")
