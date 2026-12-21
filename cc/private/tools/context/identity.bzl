"""Rules that write the selected C++ compiler identity and banner to JSON."""

load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("//cc/private/toolchain:bindings.bzl", "cc_toolchain_identity", "cc_toolchain_info", "cc_toolchain_toolchains")

visibility("private")

def _cc_context_identity_impl(ctx):
    cc_info = cc_toolchain_info(ctx)
    identity = cc_toolchain_identity(ctx)
    out = ctx.actions.declare_file(ctx.label.name + ".cc_identity.json")
    ctx.actions.write(out, json.encode({
        "configuration": ctx.bin_dir.path.split("/")[1],
        "compiler": cc_info.compiler,
        "family": identity.family,
        "driver": identity.driver,
        "abi": identity.abi,
        "target": cc_info.target_gnu_system_name,
    }) + "\n")
    return [DefaultInfo(files = depset([out]))]

cc_context_identity = rule(
    implementation = _cc_context_identity_impl,
    doc = "Writes the selected C/C++ compiler identity as JSON.",
    toolchains = cc_toolchain_toolchains(),
)

def _cc_context_exec_identity_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".cc_identity.json")
    ctx.actions.symlink(output = out, target_file = ctx.file.identity)
    return [DefaultInfo(files = depset([out]))]

cc_context_exec_identity = rule(
    implementation = _cc_context_exec_identity_impl,
    doc = "Builds the compiler identity in the exec configuration.",
    attrs = {
        "identity": attr.label(
            doc = "The cc_context_identity target to build for exec.",
            cfg = "exec",
            allow_single_file = True,
            mandatory = True,
        ),
    },
)

def _cc_compiler_banner_impl(ctx):
    cc_info = cc_toolchain_info(ctx)
    config = cc_common.configure_features(ctx = ctx, cc_toolchain = cc_info)
    variables = cc_common.create_compile_variables(feature_configuration = config, cc_toolchain = cc_info)
    compilers = {
        cc_common.get_tool_for_action(feature_configuration = config, action_name = action): None
        for action in [ACTION_NAMES.c_compile, ACTION_NAMES.cpp_compile]
    }
    out = ctx.actions.declare_file(ctx.label.name + ".cc_banner.json")
    ctx.actions.run(
        executable = ctx.executable._probe,
        arguments = [out.path] + compilers.keys(),
        inputs = cc_info.all_files,
        outputs = [out],
        env = cc_common.get_environment_variables(feature_configuration = config, action_name = ACTION_NAMES.cpp_compile, variables = variables),
        mnemonic = "CcCompilerBanner",
        progress_message = "Probing the C/C++ compiler version for %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

cc_compiler_banner = rule(
    implementation = _cc_compiler_banner_impl,
    doc = "Writes the version banner of each selected C/C++ compiler as JSON.",
    attrs = {
        "_probe": attr.label(
            doc = "The tool that runs the compiler version probe.",
            default = "//cc/private/tools/context:banner",
            cfg = "exec",
            executable = True,
        ),
    },
    fragments = ["cpp"],
    toolchains = cc_toolchain_toolchains(),
)
