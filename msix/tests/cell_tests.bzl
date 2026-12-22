"""Analysis tests for the MSIX cells, toolchain states and attribute checks."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:failure_test.bzl", "failure_test_rule")
load("//core:platform_analysistest.bzl", "platform_analysistest", "platform_target_test")
load("//tools/testing:analysis_actions.bzl", "single_action")

visibility("private")

def _failure_test(platform, extra_toolchains = []):
    settings = {"//command_line_option:platforms": str(Label(platform))}
    if extra_toolchains:
        settings["//command_line_option:extra_toolchains"] = [str(Label(t)) for t in extra_toolchains]
    return failure_test_rule(settings)

def _spec(env):
    """Returns the DxMsix action and its decoded request."""
    actions = analysistest.target_actions(env)
    action = single_action(env, "DxMsix")
    request = [a for a in actions if a.outputs.to_list()[0].path == action.argv[-1]][0]
    return action, json.decode(request.content)

def _action_impl(ctx):
    env = analysistest.begin(ctx)
    action, spec = _spec(env)
    asserts.true(env, action.argv[0].replace("\\", "/").split("/")[-1].startswith("pwsh"), "action runs " + action.argv[0])
    asserts.true(env, action.argv[-2].endswith("pack.ps1"), "packer missing from " + str(action.argv))
    asserts.equals(env, None, action.env.get("PATH"))
    asserts.equals(env, "1", action.env.get("POWERSHELL_TELEMETRY_OPTOUT"))
    asserts.equals(env, ctx.attr.arch, spec["arch"])
    asserts.equals(env, "Dx.Cell", spec["name"])
    asserts.equals(env, "Dx Cell", spec["publisher_display_name"])
    asserts.equals(env, "fake_makeappx.exe", spec["makeappx"].split("/")[-1])
    asserts.equals(
        env,
        [["exe", "cell.exe"], ["logo", "Assets/logo.png"], ["lib", "cell.dll"], ["data", "share/fixtures/package/greeting.txt"], ["notice", "licenses/NOTICE.txt"]],
        [[f["kind"], f["dest"]] for f in spec["files"]],
    )
    inputs = [f.basename for f in action.inputs.to_list()]
    for name in ["cell.exe", "cell.dll", "greeting.txt", "NOTICE.txt", "logo.png", "fake_makeappx.exe", "pack.ps1"]:
        asserts.true(env, name in inputs, name + " missing from the packaging inputs")
    outputs = sorted([f.basename for f in action.outputs.to_list()])
    asserts.equals(env, ["cell.msix", "cell.msix.identity.json"], outputs)
    return analysistest.end(env)

def _cell_test(impl, platform):
    return platform_analysistest(
        impl,
        attrs = {"arch": attr.string(mandatory = True)},
        config_settings = {
            "//command_line_option:extra_toolchains": [str(Label("//msix/tests:fake_toolchain"))],
            "//command_line_option:platforms": str(Label(platform)),
        },
    )

def _arch_impl(ctx):
    env = analysistest.begin(ctx)
    _, spec = _spec(env)
    asserts.equals(env, ctx.attr.arch, spec["arch"])
    return analysistest.end(env)

arch_on_x64_test = _cell_test(_arch_impl, "//tools/platforms:windows_x86_64_no_msvc")

arch_on_arm64_test = _cell_test(_arch_impl, "//tools/platforms:windows_arm64_no_msvc")

def _data_paths_impl(ctx):
    env = analysistest.begin(ctx)
    _, spec = _spec(env)
    asserts.equals(env, ctx.attr.expected, sorted([f["dest"] for f in spec["files"] if f["kind"] == "data"]))
    return analysistest.end(env)

data_paths_test = platform_analysistest(
    _data_paths_impl,
    attrs = {"expected": attr.string_list(mandatory = True)},
    config_settings = {
        "//command_line_option:extra_toolchains": [str(Label("//msix/tests:fake_toolchain"))],
        "//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64_no_msvc")),
    },
)

unsupported_cell_test = _failure_test("//msix:windows_x86_32", ["//msix/tests:fake_toolchain"])

_GateInfo = provider(doc = "The constraints a gate resolved to.", fields = ["labels"])

def _gate_probe_impl(ctx):
    return [_GateInfo(labels = [str(target.label) for target in ctx.attr.gate])]

gate_probe = rule(
    implementation = _gate_probe_impl,
    attrs = {"gate": attr.label_list()},
)

def _gate_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, ctx.attr.expected, analysistest.target_under_test(env)[_GateInfo].labels)
    return analysistest.end(env)

def _gate_test(extra_toolchains):
    riscv = str(Label("//tools/platforms:linux_riscv64"))
    return platform_analysistest(
        _gate_impl,
        attrs = {"expected": attr.string_list()},
        config_settings = {
            "//command_line_option:extra_execution_platforms": [riscv],
            "//command_line_option:extra_toolchains": [str(Label(t)) for t in extra_toolchains],
            "//command_line_option:host_platform": riscv,
            "//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64_no_msvc")),
        },
    )

no_windows_exec_test = _gate_test([])

tools_resolved_test = _gate_test(["//msix/tests:fake_toolchain"])

unaccepted_license_test = _failure_test("//tools/platforms:windows_x86_64_no_msvc", ["//msix/tests:unaccepted_toolchain"])

attribute_failure_test = _failure_test("//tools/platforms:windows_x86_64_no_msvc", ["//msix/tests:fake_toolchain"])

x64_action_test = _cell_test(_action_impl, "//tools/platforms:windows_x86_64_no_msvc")

arm64_action_test = _cell_test(_action_impl, "//tools/platforms:windows_arm64_no_msvc")

def _sign_env_impl(env, target):
    environment = target[RunEnvironmentInfo].environment
    asserts.equals(env, ["app.msix", "app.msix.identity.json"], sorted([p.split("/")[-1] for p in environment["DX_MSIX_PACKAGE"].split(" ")]))
    tools = [p.split("/")[-1] for p in environment["DX_MSIX_SIGNTOOL"].split(" ")]
    asserts.true(env, "signtool.exe" in tools, "signtool.exe missing from " + str(tools))

sign_env_test = platform_target_test(_sign_env_impl)

def _sign_build_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    for action in analysistest.target_actions(env):
        for arg in action.argv or []:
            asserts.false(env, "signtool" in arg or "fake_makeappx" in arg or arg.endswith("sign.ps1"), action.mnemonic + " runs " + arg)
        for output in action.outputs.to_list():
            asserts.false(env, output.basename.endswith(".msix"), action.mnemonic + " writes " + output.short_path)
    built = [f.basename for f in target[DefaultInfo].files.to_list()]
    asserts.false(env, [b for b in built if b.endswith(".msix")], "building signs " + str(built))
    runfiles = [f.basename for f in target[DefaultInfo].default_runfiles.files.to_list()]
    for name in ["cell.msix", "cell.msix.identity.json", "fake_makeappx.exe", "sign.ps1"]:
        asserts.true(env, name in runfiles, name + " is not a run input of the signer")
    environment = target[RunEnvironmentInfo].environment
    asserts.equals(env, "1", environment.get("DX_EXTRA"))
    asserts.true(env, "DX_MSIX_PFX_PASSWORD" not in environment, "the password is fixed at build time")
    return analysistest.end(env)

sign_build_test = platform_analysistest(
    _sign_build_impl,
    config_settings = {
        "//command_line_option:extra_toolchains": [str(Label("//msix/tests:fake_toolchain"))],
        "//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64_no_msvc")),
    },
)
