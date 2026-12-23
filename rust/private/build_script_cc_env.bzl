"""Make variables with the cc environment for cargo build scripts."""

load("@apple_support//lib:apple_support.bzl", "apple_support")
load("@bazel_skylib//lib:paths.bzl", "paths")
load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc:find_cc_toolchain.bzl", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("//core:msvc_crt.bzl", "MSVC_LEGACY_WIDE_STDIO")

visibility(["//rust"])

BUILD_SCRIPT_CC_ENV = {
    "AR_aarch64_pc_windows_msvc": "$(DX_BS_MSVC_LIB)",
    "AR_x86_64_pc_windows_msvc": "$(DX_BS_MSVC_LIB)",
    "CC_PREFER_CLANG_CL_OVER_MSVC": "$(DX_BS_CC_PREFER_CLANG_CL_OVER_MSVC)",
    "CFLAGS": "$(DX_BS_CFLAGS)",
    "CXXFLAGS": "$(DX_BS_CXXFLAGS)",
    "HOST_AR": "$(DX_BS_HOST_AR)",
    "HOST_CC": "$(DX_BS_HOST_CC)",
    "HOST_CFLAGS": "$(DX_BS_HOST_CFLAGS)",
    "HOST_CXX": "$(DX_BS_HOST_CXX)",
    "HOST_CXXFLAGS": "$(DX_BS_HOST_CXXFLAGS)",
    "TARGET_AR": "$(DX_BS_TARGET_AR)",
    "TARGET_CC": "$(DX_BS_TARGET_CC)",
    "TARGET_CXX": "$(DX_BS_TARGET_CXX)",
}

def _build_script_cc_env_rustc_env_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".env")
    ctx.actions.write(out, "DX_BUILD_SCRIPT_CC_ENV={}\n".format(json.encode(BUILD_SCRIPT_CC_ENV)))
    return [DefaultInfo(files = depset([out]))]

build_script_cc_env_rustc_env = rule(
    implementation = _build_script_cc_env_rustc_env_impl,
    doc = "Writes DX_BUILD_SCRIPT_CC_ENV, the env every cargo build script gets as a JSON object, for rustc_env_files.",
)

_PATH_PLACEHOLDERS = [
    apple_support.path_placeholders.xcode(),
    apple_support.path_placeholders.sdkroot(),
]

def _should_prefix_pwd(path):
    if paths.is_absolute(path) or path.startswith("${pwd}"):
        return False
    for placeholder in _PATH_PLACEHOLDERS:
        if path.startswith(placeholder):
            return False
    return True

def _pwd_tool(path):
    return "${pwd}/" + path if _should_prefix_pwd(path) else path

def _prefix_pwd_to_flag(args, flags):
    res = []
    prefix_next = False
    for arg in args:
        if prefix_next and arg in ("-Xclang", "-Xpreprocessor"):
            res.append(arg)
            continue
        handled = False
        next_prefix = False
        for flag in sorted(flags, key = len, reverse = True):
            spaced = not (flag.endswith("=") or flag.endswith(":"))
            if arg == flag:
                next_prefix = spaced
                res.append(arg)
                handled = True
                break
            if arg.startswith(flag):
                path = arg[len(flag):].strip()
                res.append(flag + "${pwd}/" + path if _should_prefix_pwd(path) else arg)
                handled = True
                break
            if spaced and prefix_next and not arg.strip().startswith("-") and _should_prefix_pwd(arg.strip()):
                res.append("${pwd}/" + arg.strip())
                handled = True
                break
        if not handled:
            res.append(arg)
        prefix_next = next_prefix
    return res

_PWD_FLAGS = [
    ["--sysroot=", "--sysroot", "-isysroot"],
    ["-resource-dir=", "-resource-dir"],
    ["-B"],
    ["-LIBPATH=", "-LIBPATH:", "-LIBPATH", "/LIBPATH:", "/LIBPATH", "-L"],
    ["@"],
    ["-isystem", "-isystem-after", "-internal-isystem", "-internal-externc-isystem", "-cxx-isystem", "-stdlib++-isystem", "/imsvc"],
    ["-fsanitize-ignorelist="],
    ["-imacros"],
    ["-ivfsoverlay", "-vfsoverlay=", "-vfsoverlay", "/vfsoverlay:", "/vfsoverlay"],
]

_DIRECT_LIB_EXTENSIONS = (".a", ".o", ".so", ".dylib")

def _pwd_flags(args):
    prefix = "/clang:"
    wrapped = [arg.startswith(prefix) for arg in args]
    args = [arg[len(prefix):] if wrapped[i] else arg for i, arg in enumerate(args)]
    for flags in _PWD_FLAGS:
        args = _prefix_pwd_to_flag(args, flags)
    args = [
        "${pwd}/" + arg if not arg.startswith("-") and _should_prefix_pwd(arg) and arg.endswith(_DIRECT_LIB_EXTENSIONS) else arg
        for arg in args
    ]
    return " ".join([prefix + arg if wrapped[i] else arg for i, arg in enumerate(args)])

def _configure(ctx, cc_toolchain):
    return cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc_toolchain,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )

_TOOL_ACTIONS = {
    "AR": ACTION_NAMES.cpp_link_static_library,
    "CC": ACTION_NAMES.c_compile,
    "CXX": ACTION_NAMES.cpp_compile,
}

def _tools(cc_toolchain, feature_configuration):
    tools = {}
    for name, action_name in _TOOL_ACTIONS.items():
        path = cc_common.get_tool_for_action(
            feature_configuration = feature_configuration,
            action_name = action_name,
        )
        if path:
            tools[name] = struct(
                path = _pwd_tool(path),
                cc_tool = struct(
                    action_name = action_name,
                    feature_configuration = feature_configuration,
                    prefix = "${pwd}/" if _should_prefix_pwd(path) else "",
                ),
            )
        else:
            ar = cc_toolchain.ar_executable if name == "AR" else None
            tools[name] = struct(path = _pwd_tool(ar) if ar else "", cc_tool = None)
    return tools

def _compile_flags(cc_toolchain, feature_configuration, action_name):
    return _pwd_flags(cc_common.get_memory_inefficient_command_line(
        feature_configuration = feature_configuration,
        action_name = action_name,
        variables = cc_common.create_compile_variables(
            feature_configuration = feature_configuration,
            cc_toolchain = cc_toolchain,
        ),
    ))

def _build_script_cc_env_impl(ctx):
    rust = ctx.toolchains["@rules_rust//rust:toolchain_type"]
    cc_toolchain = find_cc_toolchain(ctx)
    target_tools = _tools(cc_toolchain, _configure(ctx, cc_toolchain))
    cross = rust.target_flag_value != rust.exec_triple.str
    coverage = ctx.configuration.coverage_enabled
    exec_cc_toolchain = ctx.attr._exec_cc_toolchain[cc_common.CcToolchainInfo]
    if cross:
        exec_features = _configure(ctx, exec_cc_toolchain)
        host_tools = _tools(exec_cc_toolchain, exec_features)
        host_cflags = _compile_flags(exec_cc_toolchain, exec_features, ACTION_NAMES.c_compile)
        host_cxxflags = _compile_flags(exec_cc_toolchain, exec_features, ACTION_NAMES.cpp_compile)
        if coverage and rust.exec_triple.str.endswith("-windows-msvc"):
            host_cflags += " " + MSVC_LEGACY_WIDE_STDIO
    else:
        host_tools = target_tools
        host_cflags = ""
        host_cxxflags = ""
    msvc = rust.target_triple.str.endswith("-windows-msvc")
    clang_cl = msvc and paths.basename(target_tools["CC"].path).startswith("clang-cl")
    msvc_tools = [ctx.attr.clang_cl[DefaultInfo]] if msvc else []
    msvc_lib = ctx.actions.declare_file(ctx.label.name + "/msvc_lib.exe") if msvc else None
    if msvc:
        ctx.actions.symlink(output = msvc_lib, target_file = ctx.executable.msvc_lib, is_executable = True)
    variables = {
        "DX_BS_CC_PREFER_CLANG_CL_OVER_MSVC": "1" if clang_cl else "",
        "DX_BS_CFLAGS": MSVC_LEGACY_WIDE_STDIO if coverage and msvc else "",
        "DX_BS_CLANG_CL": _pwd_tool(ctx.file.clang_cl.path) if msvc else "",
        "DX_BS_CXXFLAGS": "",
        "DX_BS_HOST_CFLAGS": host_cflags,
        "DX_BS_HOST_CXXFLAGS": host_cxxflags,
        "DX_BS_MSVC_LIB": _pwd_tool(msvc_lib.path) if msvc else host_tools["AR"].path,
    }
    msvc_lib_tool = struct(file = msvc_lib, prefix = "${pwd}/") if msvc else host_tools["AR"].cc_tool
    cc_tools = {"DX_BS_MSVC_LIB": msvc_lib_tool} if msvc_lib_tool else {}
    for name in _TOOL_ACTIONS:
        for prefix, tools in [("DX_BS_HOST_", host_tools), ("DX_BS_TARGET_", target_tools)]:
            variables[prefix + name] = tools[name].path
            if tools[name].cc_tool:
                cc_tools[prefix + name] = tools[name].cc_tool
    return [
        platform_common.TemplateVariableInfo({k: v.replace("$", "$$") for k, v in variables.items()}),
        platform_common.ToolchainInfo(build_script_cc_tools = cc_tools, all_files = depset(([msvc_lib, ctx.executable.msvc_lib] if msvc else []), transitive = ([exec_cc_toolchain.all_files] if cross else []) + [depset(transitive = [tool.files, tool.default_runfiles.files]) for tool in msvc_tools])),
    ]

build_script_cc_env = rule(
    implementation = _build_script_cc_env_impl,
    doc = "Publishes `DX_BS_*` make variables with the target and exec cc tools and flags, and the exec clang-cl, for `rust_build_script`. `DX_BS_MSVC_LIB` is the archiver for the MSVC triples: one that writes relative member paths when the target is Windows, and the exec archiver otherwise. Its `ToolchainInfo.build_script_cc_tools` lets the patched `cargo_build_script` pass a `build_script_env` value that is exactly one of the cc tool variables or `$(DX_BS_MSVC_LIB)` as a path mapped runner argument.",
    attrs = {
        "clang_cl": attr.label(
            doc = "The exec clang-cl, set when the target is Windows.",
            allow_single_file = True,
            cfg = "exec",
        ),
        "_exec_cc_toolchain": attr.label(
            default = Label("@rules_cc//cc:current_cc_toolchain"),
            cfg = "exec",
        ),
        "msvc_lib": attr.label(
            doc = "The exec dx binary serving as the MSVC archiver, set when the target is Windows.",
            cfg = "exec",
            executable = True,
        ),
    },
    fragments = ["cpp"],
    toolchains = use_cc_toolchain() + ["@rules_rust//rust:toolchain_type"],
)
