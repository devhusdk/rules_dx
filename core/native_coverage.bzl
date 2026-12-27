"""Native (C/C++/LLVM) coverage collection for wrapper rules."""

load("//config:optional_cc.bzl", "OPTIONAL_CC_TOOLCHAINS")
load(":coverage_tools.bzl", "coverage_tool")
load(":platform_key.bzl", "exe_name", "macos_os_attr", "target_is_macos")
load(":wrapper.bzl", "DxDataCoverageInfo", "dx_data_coverage_info", "dx_forwarded_run_environment")

visibility(["//cc/...", "//core/...", "//deploy/...", "//erlang/...", "//ocaml/...", "//qt/...", "//rust/...", "//swift/...", "//tools/coverage/..."])

_CC_TOOLCHAIN_TYPE = "@bazel_tools//tools/cpp:toolchain_type"

def dx_native_coverage_toolchains():
    """Returns the toolchains native coverage needs to find llvm tools in the cc toolchain, none in a workspace without C or C++."""
    return OPTIONAL_CC_TOOLCHAINS

DxCoverageCcInfo = provider(
    doc = "The C++ toolchain that a test reads under coverage only.",
    fields = {"cc": "CcToolchainInfo of the target platform, or None without one."},
)

def dx_optional_cc_toolchain(ctx):
    """Returns the resolved cc toolchain, or None when the rule found or asks for none. A rule asks for it with dx_native_coverage_toolchains(), or under coverage only with a cc_toolchain attribute that names a dx_coverage_cc_toolchain."""
    forwarded = getattr(ctx.attr, "cc_toolchain", None)
    if forwarded != None:
        return forwarded[DxCoverageCcInfo].cc
    info = ctx.toolchains[_CC_TOOLCHAIN_TYPE] if _CC_TOOLCHAIN_TYPE in ctx.toolchains else None
    if info == None:
        return None
    return info.cc

dx_coverage_cc_toolchain = rule(
    implementation = lambda ctx: [DxCoverageCcInfo(cc = dx_optional_cc_toolchain(ctx))],
    doc = "Resolves the C++ toolchain for a coverage_tool, so that a rule which needs it under coverage only does not fetch it in another build.",
    toolchains = OPTIONAL_CC_TOOLCHAINS,
)

def dx_toolchain_tools(cc_toolchain, basenames):
    """Returns a dict from each of basenames to the first cc toolchain file of that name (with optional .exe), walking the toolchain files once."""
    found = {}
    if cc_toolchain == None:
        return found
    wanted = {}
    for basename in basenames:
        wanted[basename] = basename
        wanted[exe_name(basename, True)] = basename
    for f in cc_toolchain.all_files.to_list():
        basename = wanted.get(f.basename)
        if basename != None and basename not in found:
            found[basename] = f
            if len(found) == len(basenames):
                break
    return found

def dx_toolchain_tool(cc_toolchain, basename):
    """Returns the cc toolchain file named basename (with optional .exe), or None."""
    return dx_toolchain_tools(cc_toolchain, [basename]).get(basename)

def dx_native_coverage_attrs():
    """Returns the attributes native (C/C++/LLVM) coverage collection needs besides dx_native_coverage_tools()."""
    return {"_macos": macos_os_attr()}

def dx_native_coverage_tools():
    """Returns the coverage tools native (C/C++/LLVM) coverage collection needs. Bazel itself runs the tool of an attribute named _collect_cc_coverage, without the collect_native argument and also for a test without native code."""
    return {
        "collect_native": coverage_tool(Label("@dx_prebuilt//dx:collect_native"), cfg = config.exec(exec_group = "test")),
        "llvm_cov": coverage_tool(Label("@llvm//tools:llvm-cov"), allow_files = True, cfg = config.exec(exec_group = "test")),
        "llvm_profdata": coverage_tool(Label("@llvm//tools:llvm-profdata"), allow_files = True, cfg = config.exec(exec_group = "test")),
    }

def dx_gcov_tool(cc_toolchain):
    """Returns the gcov File that ships with the cc toolchain, or fails."""
    gcov_path = cc_toolchain.gcov_executable
    for f in cc_toolchain.all_files.to_list():
        if f.path == gcov_path:
            return f
    fail("the gcc toolchain does not ship gcov at " + gcov_path)

def dx_profile_tools_conflict(profiled):
    """Returns why one LLVM cannot read the profiles of all of profiled, or None."""
    for entry in profiled[1:]:
        if entry.llvm_cov.short_path != profiled[0].llvm_cov.short_path:
            return "a test collects the coverage of data executables of one LLVM only, but %s needs %s and %s needs %s" % (
                profiled[0].executable.short_path,
                profiled[0].llvm_cov.short_path,
                entry.executable.short_path,
                entry.llvm_cov.short_path,
            )
    return None

def dx_native_test_coverage(ctx, upstream, gcov = False, llvm_cov = None, llvm_profdata = None, tool_runfiles = None, data = None, test_binary = False):
    """Returns coverage providers that collect native LLVM or gcov coverage, over the data targets too when data is set, and over the test binary when test_binary is set or nothing lists objects."""
    collector = ctx.executable.collect_native
    cc_toolchain = dx_optional_cc_toolchain(ctx)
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
        toolchain_tools = dx_toolchain_tools(cc_toolchain, ["llvm-cov", "llvm-profdata"])
        toolchain_cov = toolchain_tools.get("llvm-cov")
        toolchain_profdata = toolchain_tools.get("llvm-profdata")
        if macos and toolchain_cov and toolchain_profdata:
            cc_cov = toolchain_cov
            cc_profdata = toolchain_profdata
        llvm_cov = llvm_cov or (None if macos else toolchain_cov) or ctx.executable.llvm_cov
        llvm_profdata = llvm_profdata or (None if macos else toolchain_profdata) or ctx.executable.llvm_profdata
        metadata = [collector, llvm_cov, llvm_profdata] + ([cc_cov, cc_profdata] if cc_cov else [])
    infos = [upstream[DxDataCoverageInfo]] if DxDataCoverageInfo in upstream else []
    if data != None:
        infos.append(dx_data_coverage_info(data))
    transitive = []
    profiled = [entry for info in infos for entry in info.profiled]
    for info in infos:
        transitive += [info.metadata_files, info.instrumented_files]
    for entry in profiled:
        metadata += [entry.llvm_cov, entry.llvm_profdata]
    instrumented = coverage_common.instrumented_files_info(
        ctx,
        dependency_attributes = ["upstream"],
        metadata_files = depset(metadata, transitive = transitive).to_list(),
    )
    env = {}
    env["CC_CODE_COVERAGE_SCRIPT"] = collector.path + " collect_native"
    if gcov:
        env["GCOV"] = gcov_tool.path
    else:
        if test_binary or not infos:
            env["DX_COVERAGE_CLANG_OBJECTS"] = "test_binary"
        env["LLVM_COV"] = llvm_cov.path
        env["LLVM_PROFDATA"] = llvm_profdata.path
        if cc_cov:
            env["DX_CC_LLVM_COV"] = cc_cov.path
            env["DX_CC_LLVM_PROFDATA"] = cc_profdata.path
        if profiled:
            conflict = dx_profile_tools_conflict(profiled)
            if conflict:
                fail(conflict)
            tools = profiled[0]
            env["DX_DATA_LLVM_COV"] = tools.llvm_cov.path
            env["DX_DATA_LLVM_PROFDATA"] = tools.llvm_profdata.path
            env["DX_DATA_LLVM_OBJECTS"] = "\n".join([entry.executable.short_path for entry in profiled])
            tool_runfiles = tools.runfiles if tool_runfiles == None else tool_runfiles.merge(tools.runfiles)
    return struct(
        instrumented = instrumented,
        env = dx_forwarded_run_environment(upstream, env),
        runfiles = tool_runfiles,
    )

_TOOL_ENV = ["CC_CODE_COVERAGE_SCRIPT", "DX_CC_LLVM_COV", "DX_CC_LLVM_PROFDATA", "LLVM_COV", "LLVM_PROFDATA"]

def dx_native_coverage_tool_env(environment):
    """Returns the coverage tools in the environment of dx_native_test_coverage, for a test whose executable is a launcher; DX_COVERAGE_CLANG_OBJECTS would name that launcher as a coverage object."""
    return {key: environment[key] for key in _TOOL_ENV if key in environment}
