"""Analysis check that an app library cell forwards its archive and makes every link wait for the library check."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core:platform_analysistest.bzl", "platform_analysistest")

visibility("private")

_XCODES = str(Label("//apple/private/provisioning:managed_xcodes"))

_IOS_SIM = str(Label("@apple_support//platforms:ios_sim_arm64"))

def _stub_archive_impl(ctx):
    archive = ctx.actions.declare_file("lib" + ctx.label.name + ".a")
    ctx.actions.write(archive, "")
    linking = cc_common.create_linking_context(linker_inputs = depset([cc_common.create_linker_input(
        owner = ctx.label,
        libraries = depset([cc_common.create_library_to_link(actions = ctx.actions, static_library = archive)]),
    )]))
    return [CcInfo(linking_context = linking), DefaultInfo(files = depset([archive]))]

stub_archive = rule(
    implementation = _stub_archive_impl,
    doc = "Provides a CcInfo that links one empty static archive.",
)

def _cell_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    archives = []
    inputs = []
    for linker_input in target[CcInfo].linking_context.linker_inputs.to_list():
        archives.extend([library.static_library.basename for library in linker_input.libraries])
        inputs.extend([file.basename for file in linker_input.additional_inputs])
    asserts.equals(env, ["libshare_archive.a"], archives)
    asserts.equals(env, [ctx.attr.report], inputs)
    asserts.equals(env, [ctx.attr.report], [file.basename for file in target[DefaultInfo].files.to_list()])
    return analysistest.end(env)

_cell_test = platform_analysistest(
    _cell_impl,
    attrs = {"report": attr.string(mandatory = True)},
    config_settings = {
        "//command_line_option:ios_minimum_os": "17.0",
        "//command_line_option:platforms": [_IOS_SIM],
        "//command_line_option:xcode_version_config": _XCODES,
    },
)

def library_cell_test(name, target_under_test, report, **kwargs):
    """Asserts one simulator library cell links its archive only after the check that writes report."""
    kwargs.setdefault("size", "small")
    _cell_test(name = name, target_under_test = target_under_test, report = report, **kwargs)
