"""Native (C/C++/LLVM) coverage collection for wrapper rules."""

load(":platform_key.bzl", "exe_name", "macos_os_attr", "target_is_macos")
load(":wrapper.bzl", "DxDataCoverageInfo", "dx_collect_cc_coverage_attr", "dx_data_coverage_info", "dx_forwarded_run_environment")

visibility(["//cc/...", "//deploy/...", "//erlang/...", "//ocaml/...", "//qt/...", "//rust/...", "//swift/...", "//tools/coverage/..."])

_CC_TOOLCHAIN_TYPE = "@bazel_tools//tools/cpp:toolchain_type"

def dx_native_coverage_toolchains():
    """Returns the toolchains native coverage needs to find llvm tools in the cc toolchain."""
    return [config_common.toolchain_type(_CC_TOOLCHAIN_TYPE, mandatory = False)]

def _cc_toolchain(ctx):
    info = ctx.toolchains[_CC_TOOLCHAIN_TYPE] if _CC_TOOLCHAIN_TYPE in ctx.toolchains else None
    if info == None:
        return None
    return info.cc

def dx_toolchain_tool(cc_toolchain, basename):
    """Returns the cc toolchain file named basename (with optional .exe), or None."""
    if cc_toolchain == None:
        return None
    for f in cc_toolchain.all_files.to_list():
        if f.basename == basename or f.basename == exe_name(basename, True):
            return f
    return None

def dx_native_coverage_attrs():
    """Returns the attributes native (C/C++/LLVM) coverage collection needs."""
    return dx_collect_cc_coverage_attr() | {
        "_macos": macos_os_attr(),
        "_llvm_cov": attr.label(
            default = Label("@llvm//tools:llvm-cov"),
            executable = True,
            allow_files = True,
            cfg = config.exec(exec_group = "test"),
        ),
        "_llvm_profdata": attr.label(
            default = Label("@llvm//tools:llvm-profdata"),
            executable = True,
            allow_files = True,
            cfg = config.exec(exec_group = "test"),
        ),
    }

def dx_gcov_tool(cc_toolchain):
    """Returns the gcov File that ships with the cc toolchain, or fails."""
    gcov_path = cc_toolchain.gcov_executable
    for f in cc_toolchain.all_files.to_list():
        if f.path == gcov_path:
            return f
    fail("the gcc toolchain does not ship gcov at " + gcov_path)

def dx_native_test_coverage(ctx, upstream, gcov = False, llvm_cov = None, llvm_profdata = None, tool_runfiles = None, data = None):
    """Returns coverage providers that collect native LLVM or gcov coverage, over the data targets too when data is set."""
    collector = ctx.executable._collect_cc_coverage
    cc_toolchain = _cc_toolchain(ctx)
    gcov_tool = None
    cc_cov = None
    cc_profdata = None
    if gcov:
        gcov_tool = dx_gcov_tool(cc_toolchain)
        llvm_cov = None
        llvm_profdata = None
        metadata = [collector, gcov_tool]
    else:
        macos = target_is_macos(ctx)
        toolchain_cov = dx_toolchain_tool(cc_toolchain, "llvm-cov")
        toolchain_profdata = dx_toolchain_tool(cc_toolchain, "llvm-profdata")
        if macos and toolchain_cov and toolchain_profdata:
            cc_cov = toolchain_cov
            cc_profdata = toolchain_profdata
        llvm_cov = llvm_cov or (None if macos else toolchain_cov) or ctx.executable._llvm_cov
        llvm_profdata = llvm_profdata or (None if macos else toolchain_profdata) or ctx.executable._llvm_profdata
        metadata = [collector, llvm_cov, llvm_profdata] + ([cc_cov, cc_profdata] if cc_cov else [])
    infos = [upstream[DxDataCoverageInfo]] if DxDataCoverageInfo in upstream else []
    if data != None:
        infos.append(dx_data_coverage_info(data))
    transitive = []
    for info in infos:
        transitive += [info.metadata_files, info.instrumented_files]
    instrumented = coverage_common.instrumented_files_info(
        ctx,
        dependency_attributes = ["upstream"],
        metadata_files = depset(metadata, transitive = transitive).to_list(),
    )
    env = {}
    env["CC_CODE_COVERAGE_SCRIPT"] = collector.path
    if gcov:
        env["GCOV"] = gcov_tool.path
    else:
        if not infos:
            env["DX_COVERAGE_CLANG_OBJECTS"] = "test_binary"
        env["LLVM_COV"] = llvm_cov.path
        env["LLVM_PROFDATA"] = llvm_profdata.path
        if cc_cov:
            env["DX_CC_LLVM_COV"] = cc_cov.path
            env["DX_CC_LLVM_PROFDATA"] = cc_profdata.path
    return struct(
        instrumented = instrumented,
        env = dx_forwarded_run_environment(upstream, env),
        runfiles = tool_runfiles,
    )
