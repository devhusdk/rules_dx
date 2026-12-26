"""Analysis test for the C/C++ tool identity of cargo build script actions."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_dx//core:failure_test.bzl", "failure_test_rule")
load("@rules_dx//core:msvc_crt.bzl", "MSVC_CRT_FROM_RUST", "MSVC_STATIC_CRT")
load("@rules_dx//core:platform_analysistest.bzl", "platform_analysistest")
load("@rules_dx//core:platform_key.bzl", "platform_constraints")
load("@rules_dx//core/testing:defs.bzl", "coverage_subject_settings")
load("@rules_dx//rust/tests:crate_build_script_tests.bzl", "build_script_env", "build_script_runs", "build_script_runs_aspect")
load("@rules_dx//tools/testing:analysis_actions.bzl", "actions_with_mnemonic", "single_action")

visibility("private")

def _relative(value):
    if value.startswith("${pwd}/"):
        return value[len("${pwd}/"):]
    return value

def _config_free(path):
    parts = path.split("/", 2)
    return "/".join([parts[0], "cfg", parts[2]]) if parts[0] == "bazel-out" and len(parts) == 3 else path

def _input_paths(action):
    paths = {}
    for f in action.inputs.to_list():
        paths[f.path] = True
        paths[_config_free(f.path)] = True
    return paths

def _tool_inputs_test_impl(ctx):
    env = analysistest.begin(ctx)
    action = single_action(env, "CargoBuildScriptRun")
    inputs = _input_paths(action)
    for name in ["CC", "CXX", "AR", "HOST_CC", "HOST_CXX", "HOST_AR", "TARGET_CC", "TARGET_CXX", "TARGET_AR"]:
        value = _relative(build_script_env(action).get(name, ""))
        asserts.true(env, value != "", "{} is not set".format(name))
        asserts.false(env, value.startswith("/"), "{} is absolute: {}".format(name, value))
        asserts.true(env, value in inputs, "{} is not a declared input: {}".format(name, value))
    return analysistest.end(env)

build_script_tool_inputs_test = platform_analysistest(_tool_inputs_test_impl)

build_script_generated_tool_inputs_test = platform_analysistest(_tool_inputs_test_impl, config_settings = {
    "//command_line_option:extra_toolchains": [str(Label("//cc/tests/fixtures/external_toolchain:generated_tool_toolchain"))],
})

def _assert_msvc_librarian(env, action):
    target = build_script_env(action).get("TARGET", "")
    expected = ["AR_" + target.replace("-", "_")] if target.endswith("-windows-msvc") else []
    found = [name for name in build_script_env(action) if name.startswith("AR_")]
    asserts.equals(env, expected, found, "only an MSVC target has an archiver of its own")
    for name in found:
        value = _relative(build_script_env(action)[name])
        asserts.true(env, value in _input_paths(action), "{} is not a declared input: {}".format(name, value))
        asserts.true(env, value.endswith("/msvc_lib.exe"), "cc-rs writes absolute member paths into an MSVC archive without msvc_lib: {}".format(value))

def _host_env_impl(ctx):
    env = analysistest.begin(ctx)
    action = _run_action(env)
    _assert_no_host_flags(env, action)
    for name in ["CC", "CXX", "AR"]:
        asserts.true(env, "TARGET_" + name in build_script_env(action), "TARGET_{} is not set".format(name))
        asserts.equals(env, build_script_env(action).get("TARGET_" + name), build_script_env(action).get("HOST_" + name), "HOST_{} is not TARGET_{}".format(name, name))
    _assert_msvc_librarian(env, action)
    for name in _C_FLAGS + _CXX_FLAGS:
        value = build_script_env(action).get(name, "")
        asserts.equals(env, 1, len(_prefix_maps(value)), "{} has not exactly one of {}: {}".format(name, _PREFIX_MAPS, value))
    cxxflags = (build_script_env(action).get("CXXFLAGS", "") + " " + build_script_env(action).get("HOST_CXXFLAGS", "")).split(" ")
    libcxx = [part for part in cxxflags if "libcxx_headers_include_search_directory" in part]
    asserts.true(env, len(libcxx) <= 1, "libc++ headers are on the include path twice, which breaks #include_next: {}".format(libcxx))
    return analysistest.end(env)

build_script_host_env_test = platform_analysistest(_host_env_impl)

def _hub_env_impl(ctx):
    env = analysistest.begin(ctx)
    runs = build_script_runs(env)
    asserts.equals(env, 1, len(runs))
    action = runs[0]
    inputs = _input_paths(action)
    for name in ["HOST_CC", "TARGET_CC"]:
        value = _relative(build_script_env(action).get(name, ""))
        asserts.true(env, value != "", "{} is not set".format(name))
        asserts.true(env, value in inputs, "{} is not a declared input: {}".format(name, value))
    _assert_no_target_flags(env, action)
    return analysistest.end(env)

build_script_hub_env_test = platform_analysistest(_hub_env_impl, extra_target_under_test_aspects = [build_script_runs_aspect])

_COMPILER = str(Label("@rules_dx//cc:compiler"))
_LINKER_PREFERENCE = str(Label("@rules_rust//rust/settings:toolchain_linker_preference"))

def _run_action(env):
    return single_action(env, "CargoBuildScriptRun")

def _gcc_impl(ctx):
    env = analysistest.begin(ctx)
    action = _run_action(env)
    inputs = _input_paths(action)
    for name in ["CC", "CXX", "AR"]:
        value = _relative(build_script_env(action).get(name, ""))
        asserts.true(env, ctx.attr.gcc in value, "{} is not the pinned GCC: {}".format(name, value))
        asserts.false(env, "_cross" in value, "{} is a cross GCC: {}".format(name, value))
        asserts.true(env, value in inputs, "{} is not a declared input: {}".format(name, value))
    _assert_no_host_flags(env, action)
    _assert_no_target_flags(env, action)
    for name, value in build_script_env(action).items():
        if name in ["CC", "CXX", "AR"]:
            continue
        for part in value.split(" "):
            asserts.false(env, part.startswith("/usr") or part.startswith("-L/usr") or part.startswith("-L/lib"), "host path in {}: {}".format(name, value))
    return analysistest.end(env)

def _llvm_impl(ctx):
    env = analysistest.begin(ctx)
    action = _run_action(env)
    inputs = _input_paths(action)
    for name in ["CC", "CXX", "AR"]:
        value = _relative(build_script_env(action).get(name, ""))
        asserts.false(env, "dx_gcc" in value, "{} is GCC under llvm: {}".format(name, value))
        asserts.true(env, "llvm_toolchain" in value, "{} is not the LLVM toolchain: {}".format(name, value))
        asserts.true(env, value in inputs, "{} is not a declared input: {}".format(name, value))
    clang_cl = "1" if build_script_env(action).get("TARGET", "").endswith("-windows-msvc") else None
    asserts.equals(env, clang_cl, build_script_env(action).get(_PREFER_CLANG_CL), "cc-rs gives clang-cl the env of a host cl.exe unless it prefers clang-cl")
    return analysistest.end(env)

_WINDOWS = str(Label("@rules_dx//tools/platforms:windows_x86_64"))
_UNDEF_ISO_STDIO = "/U_CRT_STDIO_ISO_WIDE_SPECIFIERS"
_PREFER_CLANG_CL = "CC_PREFER_CLANG_CL_OVER_MSVC"
_FILE_PREFIX_MAP = "-ffile-prefix-map=${pwd}=."
_PREFIX_MAPS = [_FILE_PREFIX_MAP, "/clang:" + _FILE_PREFIX_MAP]
_C_FLAGS = ["CFLAGS"]
_CXX_FLAGS = ["CXXFLAGS"]

def _prefix_maps(value):
    return [part for part in value.split(" ") if part in _PREFIX_MAPS]

def _assert_no_target_flags(env, action):
    for name in ["TARGET_CFLAGS", "TARGET_CXXFLAGS"]:
        asserts.false(env, name in build_script_env(action), "{} is set, so cc-rs adds CFLAGS twice: {}".format(name, build_script_env(action).get(name)))

def _assert_no_host_flags(env, action):
    for name in ["HOST_CFLAGS", "HOST_CXXFLAGS"]:
        asserts.false(env, name in build_script_env(action), "{} is set although HOST == TARGET, so cc-rs adds CFLAGS twice: {}".format(name, build_script_env(action).get(name)))

def _provisioned(path):
    path = path.replace("\\", "/")
    return path.startswith("external/") or path.startswith("${pwd}/external/") or "dx_msvc" in path

def _msvc_impl(ctx):
    env = analysistest.begin(ctx)
    action = _run_action(env)
    asserts.false(env, _PREFER_CLANG_CL in build_script_env(action), "cc-rs prefers clang-cl under cl.exe")
    inputs = {f.path.lower(): True for f in action.inputs.to_list()}
    for name, tool in [("CC", "cl.exe"), ("CXX", "cl.exe"), ("AR", "lib.exe"), ("TARGET_CC", "cl.exe"), ("TARGET_CXX", "cl.exe"), ("TARGET_AR", "lib.exe")]:
        value = _relative(build_script_env(action).get(name, ""))
        asserts.true(env, value.lower().endswith(tool), "{} is not {}: {}".format(name, tool, value))
        asserts.true(env, value.lower() in inputs, "{} is not a declared input: {}; inputs named {}: {}".format(name, value, tool, [p for p in inputs if p.endswith("/" + tool)]))
    include = build_script_env(action).get("INCLUDE", "")
    asserts.true(env, include != "", "INCLUDE is not set")
    for part in include.split(";"):
        asserts.true(env, _provisioned(part), "INCLUDE entry outside the provisioned SDK: {}".format(part))
    for name in ["LIB", "LIBPATH", "PATH"]:
        for part in build_script_env(action).get(name, "").split(";"):
            asserts.true(env, part == "" or _provisioned(part), "{} entry outside the provisioned SDK: {}".format(name, part))
    for name in ["VCINSTALLDIR", "VSINSTALLDIR", "WindowsSdkDir"]:
        asserts.false(env, name in build_script_env(action), "{} leaks a preinstalled Visual Studio: {}".format(name, build_script_env(action).get(name)))
    for name in _C_FLAGS + _CXX_FLAGS:
        value = build_script_env(action).get(name, "")
        asserts.false(env, _UNDEF_ISO_STDIO in value.split(" "), "{} drops ISO wide stdio outside coverage: {}".format(name, value))
        asserts.equals(env, [], _prefix_maps(value), "{} has a prefix map cl.exe does not take: {}".format(name, value))
    _assert_no_host_flags(env, action)
    return analysistest.end(env)

def _msvc_coverage_impl(ctx):
    env = analysistest.begin(ctx)
    runs = build_script_runs(env)
    asserts.equals(env, 1, len(runs), "CargoBuildScriptRun actions")
    for name in _C_FLAGS:
        value = build_script_env(runs[0]).get(name, "")
        asserts.true(env, _UNDEF_ISO_STDIO in value.split(" "), "{} keeps ISO wide stdio under coverage: {}".format(name, value))
    return analysistest.end(env)

_msvc_coverage_test = platform_analysistest(
    _msvc_coverage_impl,
    config_settings = coverage_subject_settings() | {"//command_line_option:features": ["-coverage", "-gcc_coverage_map_format"], "//command_line_option:platforms": _WINDOWS},
    extra_target_under_test_aspects = [build_script_runs_aspect],
)

_GCC_ATTRS = {"gcc": attr.string(default = "dx_gcc_linux_x86_64")}

_gcc_test = platform_analysistest(_gcc_impl, config_settings = {_COMPILER: "gcc"}, attrs = _GCC_ATTRS)
_llvm_test = platform_analysistest(_llvm_impl, config_settings = {_COMPILER: "llvm"})
_msvc_test = platform_analysistest(_msvc_impl, config_settings = {_COMPILER: "msvc"})

def _libstdcxx_impl(ctx):
    env = analysistest.begin(ctx)
    links = actions_with_mnemonic(env, "Rustc")
    asserts.true(env, len(links) > 0, "no rustc action")
    for action in links:
        archives = [f.path for f in action.inputs.to_list() if f.path.endswith("/lib64/libstdc++.a")]
        asserts.true(env, len(archives) > 0, "libstdc++.a is not an input of {}".format(action.outputs.to_list()))
        for path in archives:
            asserts.true(env, ctx.attr.gcc in path, "libstdc++.a is not from the pinned GCC: {}".format(path))
            asserts.false(env, "_cross" in path, "libstdc++.a is from a cross GCC: {}".format(path))
    return analysistest.end(env)

_libstdcxx_test = platform_analysistest(_libstdcxx_impl, config_settings = {_COMPILER: "gcc"}, attrs = _GCC_ATTRS)

def build_script_libstdcxx_test(name, target):
    """Asserts a binary using the C++ build script links libstdc++ from the pinned GCC."""
    _libstdcxx_test(
        name = name,
        size = "small",
        target_compatible_with = platform_constraints("linux_x86_64"),
        target_under_test = target,
    )
    _libstdcxx_test(
        name = name + "_arm64",
        size = "small",
        gcc = "dx_gcc_linux_aarch64",
        target_compatible_with = platform_constraints("linux_arm64"),
        target_under_test = target,
    )

def build_script_compiler_tests(name, target):
    """Asserts the build script runs with the pinned GCC and with LLVM."""
    tests = []
    for compiler, rule in [("gcc", _gcc_test), ("llvm", _llvm_test)]:
        test = "{}_{}".format(name, compiler)
        rule(
            name = test,
            size = "small",
            target_compatible_with = platform_constraints("linux_x86_64"),
            target_under_test = target,
        )
        tests.append(test)
        if compiler == "gcc":
            arm64 = test + "_arm64"
            rule(
                name = arm64,
                size = "small",
                gcc = "dx_gcc_linux_aarch64",
                target_compatible_with = platform_constraints("linux_arm64"),
                target_under_test = target,
            )
            tests.append(arm64)
    llvm_windows = name + "_llvm_windows"
    _llvm_test(
        name = llvm_windows,
        size = "small",
        target_compatible_with = platform_constraints("windows_x86_64"),
        target_under_test = target,
    )
    tests.append(llvm_windows)
    native.test_suite(name = name, tests = tests)

cross_build_script_tool_inputs_test = platform_analysistest(
    _tool_inputs_test_impl,
    config_settings = {"//command_line_option:platforms": str(Label("@rules_dx//tools/platforms:linux_arm64")), _COMPILER: "llvm"},
)

def _cross_gcc_impl(ctx):
    env = analysistest.begin(ctx)
    action = _run_action(env)
    for name in ["CC", "CXX", "AR", "TARGET_CC", "TARGET_CXX", "TARGET_AR"]:
        value = build_script_env(action).get(name, "")
        asserts.true(env, "dx_gcc_linux_aarch64_cross" in value, "{} is not the aarch64 cross GCC: {}".format(name, value))
    for name in ["HOST_CC", "HOST_CXX", "HOST_AR"]:
        value = build_script_env(action).get(name, "")
        asserts.true(env, "dx_gcc_linux_x86_64" in value, "{} is not the exec GCC: {}".format(name, value))
        asserts.false(env, "aarch64" in value, "{} is the target toolchain: {}".format(name, value))
    cflags = build_script_env(action).get("CFLAGS", "")
    asserts.true(env, "aarch64-linux" in cflags, "CFLAGS does not target aarch64: {}".format(cflags))
    asserts.false(env, "dx_gcc_linux_x86_64" in cflags, "CFLAGS uses the exec GCC: {}".format(cflags))
    for name in ["HOST_CFLAGS", "HOST_CXXFLAGS"]:
        value = build_script_env(action).get(name, "")
        asserts.true(env, "dx_gcc_linux_x86_64" in value, "{} lacks the exec GCC paths: {}".format(name, value))
        asserts.equals(env, 1, len(_prefix_maps(value)), "{} has not exactly one of {}: {}".format(name, _PREFIX_MAPS, value))
        asserts.false(env, "aarch64_cross" in value, "{} has target GCC paths: {}".format(name, value))
    _assert_no_target_flags(env, action)
    for name, value in build_script_env(action).items():
        for part in value.split(" "):
            asserts.false(env, part.startswith("/usr") or part.startswith("-L/usr"), "host path in {}: {}".format(name, value))
    return analysistest.end(env)

def _assert_host_llvm_flags(env, action, name):
    parts = build_script_env(action).get(name, "").split(" ")
    asserts.true(env, "x86_64-linux-gnu" in parts, "{} does not target the exec platform: {}".format(name, parts))

def _cross_llvm_impl(ctx):
    env = analysistest.begin(ctx)
    action = _run_action(env)
    for name in ["CFLAGS", "CXXFLAGS"]:
        parts = build_script_env(action).get(name, "").split(" ")
        asserts.true(env, "aarch64-linux-gnu" in parts, "{} does not target aarch64: {}".format(name, parts))
        asserts.false(env, "x86_64-linux-gnu" in parts, "{} targets x86_64: {}".format(name, parts))
        _assert_host_llvm_flags(env, action, "HOST_" + name)
    for name in ["HOST_CC", "HOST_CXX", "HOST_AR", "TARGET_CC", "TARGET_CXX", "TARGET_AR"]:
        value = build_script_env(action).get(name, "")
        asserts.false(env, "dx_gcc" in value, "{} is GCC under llvm: {}".format(name, value))
    return analysistest.end(env)

def _cross_windows_impl(ctx):
    env = analysistest.begin(ctx)
    action = _run_action(env)
    script_env = build_script_env(action)
    inputs = _input_paths(action)
    for name in ["CC", "CXX"]:
        target = _relative(script_env.get("TARGET_" + name, ""))
        host = _relative(script_env.get("HOST_" + name, ""))
        asserts.true(env, target.split("/")[-1].startswith("clang-cl"), "TARGET_{} is not clang-cl: {}".format(name, target))
        asserts.false(env, host == "" or "clang-cl" in host, "HOST_{} is not the exec compiler: {}".format(name, host))
        for tool in [target, host]:
            asserts.true(env, tool in inputs, "{} is not a declared input: {}".format(name, tool))
    asserts.equals(env, "1", script_env.get(_PREFER_CLANG_CL), "cc-rs gives clang-cl the env of a host cl.exe unless it prefers clang-cl")
    for name in ["HOST_CFLAGS", "HOST_CXXFLAGS"]:
        _assert_host_llvm_flags(env, action, name)
    _assert_no_target_flags(env, action)
    _assert_msvc_librarian(env, action)
    return analysistest.end(env)

_CROSS = {"//command_line_option:platforms": str(Label("@rules_dx//tools/platforms:linux_arm64"))}
_cross_gcc_test = platform_analysistest(_cross_gcc_impl, config_settings = dict(_CROSS, **{_COMPILER: "gcc"}))
_cross_llvm_test = platform_analysistest(_cross_llvm_impl, config_settings = dict(_CROSS, **{_COMPILER: "llvm"}))
_cross_windows_test = platform_analysistest(_cross_windows_impl, config_settings = {"//command_line_option:platforms": _WINDOWS, _COMPILER: "llvm"})

def cross_build_script_identity_tests(name, target):
    """Asserts a cross build script gets the target toolchain and HOST_* the exec toolchain."""
    tests = []
    for variant, rule in [("gcc", _cross_gcc_test), ("llvm", _cross_llvm_test), ("windows", _cross_windows_test)]:
        test = "{}_{}".format(name, variant)
        rule(
            name = test,
            size = "small",
            target_compatible_with = platform_constraints("linux_x86_64"),
            target_under_test = target,
        )
        tests.append(test)
    native.test_suite(name = name, tests = tests)

def build_script_msvc_test(name, target):
    """Asserts the build script runs with the provisioned cl.exe and lib.exe on Windows x64."""
    _msvc_test(
        name = name,
        size = "small",
        target_compatible_with = platform_constraints("windows_x86_64"),
        target_under_test = target,
    )

def _rustc_action(env):
    return single_action(env, "Rustc")

def _link_args(action):
    linker = ""
    link_args = []
    for part in action.argv:
        if part.startswith("--codegen=linker="):
            linker = part[len("--codegen=linker="):]
        elif part.startswith("-Clink-arg="):
            link_args.append(part[len("-Clink-arg="):])
        elif part.startswith("--codegen=link-arg="):
            link_args.append(part[len("--codegen=link-arg="):])
    return linker, link_args

def _link_gcc_impl(ctx):
    env = analysistest.begin(ctx)
    action = _rustc_action(env)
    linker, link_args = _link_args(action)
    asserts.true(env, ctx.attr.gcc in linker, "linker is not the pinned GCC: {}".format(linker))
    asserts.false(env, "_cross" in linker, "linker is a cross GCC: {}".format(linker))
    asserts.true(env, "-l:libstdc++.a" in link_args, "libstdc++.a is not linked: {}".format(link_args))
    asserts.true(env, "-l:libgcc.a" in link_args, "libgcc.a is not linked: {}".format(link_args))
    if "-l:libstdc++.a" in link_args and "-l:libgcc.a" in link_args:
        asserts.true(env, link_args.index("-l:libgcc.a") > link_args.index("-l:libstdc++.a"), "libgcc.a must follow libstdc++.a: {}".format(link_args))
    for arg in link_args:
        if arg.startswith("-L") or arg.startswith("-B"):
            asserts.true(env, arg[2:].startswith("external/+cc+" + ctx.attr.gcc), "search path outside the pinned GCC: {}".format(arg))
    for part in action.argv:
        for prefix in ["/usr", "/lib", "-L/usr", "-L/lib"]:
            asserts.false(env, part.startswith(prefix), "host path in rustc argv: {}".format(part))
    return analysistest.end(env)

def _link_llvm_impl(ctx):
    env = analysistest.begin(ctx)
    linker, _ = _link_args(_rustc_action(env))
    asserts.false(env, "dx_gcc" in linker, "linker is GCC under llvm: {}".format(linker))
    return analysistest.end(env)

def _link_windows_impl(ctx):
    env = analysistest.begin(ctx)
    linker, _ = _link_args(_rustc_action(env))
    name = linker.replace("\\", "/").split("/")[-1]
    asserts.true(env, name in ["msvc_link", "msvc_link.exe"], "linker is not msvc_link: {}".format(linker))
    asserts.false(env, "clang-cl" in linker, "linker is clang-cl: {}".format(linker))
    action = _rustc_action(env)
    _, link_args = _link_args(action)
    libpaths = [arg[len("-LIBPATH:"):] for arg in link_args if arg.startswith("-LIBPATH:")]
    inputs = [f.path for f in action.inputs.to_list()]
    linker_in_bin = linker.split("/bin/", 1)[-1]
    asserts.true(env, [p for p in inputs if p.split("/bin/", 1)[-1] == linker_in_bin] != [], "linker is not an action input: {}".format(linker))
    for suffix in ["/um/x64", "/ucrt/x64"]:
        dirs = [d for d in libpaths if d.endswith(suffix)]
        asserts.true(env, len(dirs) > 0, "no Windows SDK {} lib dir in the link args: {}".format(suffix, link_args))
        for d in dirs:
            asserts.true(env, d.startswith("external/"), "Windows SDK lib dir is outside the execroot: {}".format(d))
            asserts.true(env, [p for p in inputs if p.startswith(d + "/")] != [], "Windows SDK lib dir is not an action input: {}".format(d))
    lib = action.env.get("LIB", "")
    asserts.false(env, "__hermetic_llvm_empty_lib__" in lib, "LIB is the empty marker: {}".format(lib))
    lib_dirs = lib.split(";")
    for suffix in ["/um/x64", "/ucrt/x64"]:
        asserts.true(env, [d for d in lib_dirs if d.endswith(suffix)] != [], "no Windows SDK {} lib dir in LIB: {}".format(suffix, lib))
    asserts.true(env, len(lib_dirs) >= 5, "LIB lacks the MSVC CRT and support lib dirs: {}".format(lib))
    for d in lib_dirs:
        asserts.true(env, d in libpaths, "LIB dir is not a -LIBPATH: of the Rust link: {}".format(d))
    default_libs = [arg[len("-DEFAULTLIB:"):].lower() for arg in link_args if arg.startswith("-DEFAULTLIB:")]
    asserts.true(env, "libc++.lib" in default_libs, "libc++.lib is not a default lib of the Rust link: {}".format(link_args))
    for crt in ["libcmt.lib", "msvcrt.lib"]:
        asserts.false(env, crt in default_libs, "the cc toolchain CRT reached the Rust link, rustc picks it: {}".format(link_args))
    for part in action.argv:
        asserts.false(env, "/clang:" in part, "clang-cl arg passed to rust-lld: {}".format(part))
    for flag in ["/PDBALTPATH:%_PDB%", "/pdbsourcepath:.", "/lldignoreenv"]:
        asserts.true(env, flag in link_args, "the Rust link lacks the reproducible flag {}: {}".format(flag, link_args))
    for arg in link_args:
        if arg.startswith(("/", "-")) and ":" not in arg:
            continue
        value = arg.split(":", 1)[-1] if arg.startswith(("/", "-")) else arg
        asserts.false(env, value.startswith("/") or value[1:3] in [":/", ":\\"], "the Rust link has an absolute path: {}".format(arg))
    return analysistest.end(env)

_link_gcc_test = platform_analysistest(_link_gcc_impl, config_settings = {_COMPILER: "gcc"}, attrs = _GCC_ATTRS)
_link_llvm_test = platform_analysistest(_link_llvm_impl, config_settings = {_COMPILER: "llvm"})

_link_windows_test = platform_analysistest(_link_windows_impl, config_settings = {
    _COMPILER: "llvm",
    _LINKER_PREFERENCE: "rust",
    "//command_line_option:features": MSVC_STATIC_CRT,
    str(Label(MSVC_CRT_FROM_RUST)): True,
})

def rust_link_windows_test(name, target):
    """Asserts the Rust link step uses msvc_link with reproducible flags and not clang-cl on Windows x64."""
    _link_windows_test(
        name = name,
        size = "small",
        target_compatible_with = platform_constraints("windows_x86_64"),
        target_under_test = target,
    )

def _static_archive_link_impl(ctx):
    env = analysistest.begin(ctx)
    _, link_args = _link_args(_rustc_action(env))
    asserts.false(env, "-lnative_c_upstream" in link_args, "native_c_upstream is linked by name: {}".format(link_args))
    archives = [arg for arg in link_args if arg.endswith("/libnative_c_upstream.a") or arg.endswith("/libnative_c_upstream.pic.a")]
    asserts.true(env, len(archives) > 0, "native_c_upstream archive is not linked by path: {}".format(link_args))
    return analysistest.end(env)

_static_archive_link_test = platform_analysistest(_static_archive_link_impl)

def rust_static_archive_link_test(name, target, **kwargs):
    """Asserts the Rust link step links the native static archive by path, not by name, on Linux."""
    _static_archive_link_test(
        name = name,
        target_compatible_with = ["@platforms//os:linux"],
        target_under_test = target,
        **kwargs,
    )

def rust_link_compiler_tests(name, target):
    """Asserts the Rust link step uses the pinned GCC under gcc and not under llvm."""
    tests = []
    for compiler, rule in [("gcc", _link_gcc_test), ("llvm", _link_llvm_test)]:
        test = "{}_{}".format(name, compiler)
        rule(
            name = test,
            size = "small",
            target_compatible_with = platform_constraints("linux_x86_64"),
            target_under_test = target,
        )
        tests.append(test)
        if compiler == "gcc":
            arm64 = test + "_arm64"
            rule(
                name = arm64,
                size = "small",
                gcc = "dx_gcc_linux_aarch64",
                target_compatible_with = platform_constraints("linux_arm64"),
                target_under_test = target,
            )
            tests.append(arm64)
    native.test_suite(name = name, tests = tests)

_EXTRA_RUSTC_FLAG = str(Label("@rules_rust//rust/settings:extra_rustc_flag"))
_CRT_CONFIG = {
    _COMPILER: "msvc",
    _EXTRA_RUSTC_FLAG: ["-Ctarget-feature=+crt-static"],
}
_CRT_CONFIG_LLVM = {
    _COMPILER: "llvm",
    _EXTRA_RUSTC_FLAG: ["-Ctarget-feature=+crt-static"],
}

def _crt_ok_impl(ctx):
    env = analysistest.begin(ctx)
    return analysistest.end(env)

_crt_ok_test = platform_analysistest(_crt_ok_impl, config_settings = _CRT_CONFIG)
_crt_target_flag_test = platform_analysistest(_crt_ok_impl, config_settings = {_COMPILER: "msvc"})
_crt_bad_test = failure_test_rule(_CRT_CONFIG)
_crt_mixed_actions_test = failure_test_rule({_COMPILER: "msvc"})
_crt_ok_llvm_test = platform_analysistest(_crt_ok_impl, config_settings = _CRT_CONFIG_LLVM)
_crt_bad_llvm_test = failure_test_rule(_CRT_CONFIG_LLVM)
_crt_exec_flag_test = platform_analysistest(_crt_ok_impl, config_settings = {
    _COMPILER: "msvc",
    str(Label("@rules_rust//rust/settings:extra_exec_rustc_flag")): ["-Ctarget-feature=+crt-static"],
})

def _exec_crate_impl(_ctx):
    return []

_exec_crate = rule(
    implementation = _exec_crate_impl,
    doc = "Builds a crate as an exec tool.",
    attrs = {"crate": attr.label(cfg = "exec", doc = "The crate to build in the exec configuration.")},
)

_CRT_MISMATCH = {"expected_failure_substring": "MSVC CRT mismatch"}

def _mixed_crt_actions_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(out, "")
    tool = ctx.actions.declare_file(ctx.label.name + ".tool")
    ctx.actions.write(tool, "", is_executable = True)
    ctx.actions.run(executable = tool, outputs = [ctx.actions.declare_file(ctx.label.name + ".obj")], arguments = ["/MD"], mnemonic = "CppCompile")
    ctx.actions.run(executable = tool, outputs = [ctx.actions.declare_file(ctx.label.name + ".rlib")], arguments = ["-Ctarget-feature=+crt-static"], mnemonic = "Rustc")
    return [CcInfo(), DefaultInfo(files = depset([out]))]

mixed_crt_actions = rule(
    implementation = _mixed_crt_actions_impl,
    doc = "A target that registers a /MD CppCompile action before a +crt-static Rustc action.",
)

def rust_msvc_crt_mixed_actions_test(name, target):
    """Asserts a /MD CppCompile action does not hide a later +crt-static Rustc action in the same target."""
    _crt_mixed_actions_test(
        name = name,
        size = "small",
        target_compatible_with = platform_constraints("windows_x86_64"),
        target_under_test = target,
        **_CRT_MISMATCH,
    )

def rust_msvc_crt_tests(name, ok, bad, target_flag):
    """Asserts +crt-static Rust accepts /MT C deps and rejects /MD ones under cl.exe and clang-cl."""
    ok_name = name + "_ok"
    bad_name = name + "_bad"
    target_flag_name = name + "_target_flag"
    exec_flag_name = name + "_exec_flag"
    _exec_crate(name = exec_flag_name + "_crate", crate = ok, testonly = True, tags = ["manual"])
    ok_llvm_name = name + "_ok_llvm"
    bad_llvm_name = name + "_bad_llvm"
    cases = [
        (ok_name, _crt_ok_test, ok, {}),
        (bad_name, _crt_bad_test, bad, _CRT_MISMATCH),
        (target_flag_name, _crt_target_flag_test, target_flag, {}),
        (exec_flag_name, _crt_exec_flag_test, exec_flag_name + "_crate", {}),
        (ok_llvm_name, _crt_ok_llvm_test, ok, {}),
        (bad_llvm_name, _crt_bad_llvm_test, bad, _CRT_MISMATCH),
    ]
    for test, rule, target, expected in cases:
        rule(
            name = test,
            size = "small",
            target_compatible_with = platform_constraints("windows_x86_64"),
            target_under_test = target,
            **expected,
        )
    native.test_suite(name = name, tests = [ok_name, bad_name, target_flag_name, exec_flag_name, ok_llvm_name, bad_llvm_name])

def rust_msvc_crt_library_tests(name, shared, static, cc_consumer):
    """Asserts +crt-static Rust shared and static libraries reject /MD C deps on MSVC."""
    tests = []
    for kind, target in [("shared", shared), ("static", static), ("cc_consumer", cc_consumer)]:
        test = "{}_{}_bad".format(name, kind)
        _crt_bad_test(
            name = test,
            size = "small",
            target_compatible_with = platform_constraints("windows_x86_64"),
            target_under_test = target,
            **_CRT_MISMATCH,
        )
        tests.append(test)
    native.test_suite(name = name, tests = tests)

def _crt_agrees_impl(ctx):
    env = analysistest.begin(ctx)
    action = _run_action(env)
    queried = "--target_rustc_flag=-Ctarget-feature=+crt-static" in action.argv
    asserts.equals(env, ctx.attr.static, queried, "CARGO_CFG_TARGET_FEATURE, from which cc-rs picks the CRT, has crt-static")
    expected = "/MT" if ctx.attr.static else "/MD"
    for name in _C_FLAGS + _CXX_FLAGS:
        crt = [part for part in build_script_env(action).get(name, "").split(" ") if part.startswith(("/MD", "/MT"))]
        asserts.equals(env, [expected], crt, "{} picks another CRT than cc-rs".format(name))
    return analysistest.end(env)

def _crt_agrees_rule(compiler, flags):
    return platform_analysistest(
        _crt_agrees_impl,
        attrs = {"static": attr.bool(doc = "Whether rustc links the static CRT.")},
        config_settings = {"//command_line_option:platforms": _WINDOWS, _COMPILER: compiler, _EXTRA_RUSTC_FLAG: flags},
    )

_crt_static_llvm_test = _crt_agrees_rule("llvm", ["-Ctarget-feature=+crt-static"])
_crt_static_msvc_test = _crt_agrees_rule("msvc", ["-Ctarget-feature=+crt-static"])
_crt_dynamic_llvm_test = _crt_agrees_rule("llvm", [])
_crt_dynamic_msvc_test = _crt_agrees_rule("msvc", [])

def build_script_crt_tests(name, target):
    """Asserts a Windows build script gets the CRT of rustc both from the cfg query and from its C and C++ flags."""
    tests = []
    for variant, rule, static, host in [
        ("static_llvm", _crt_static_llvm_test, True, "linux_x86_64"),
        ("static_msvc", _crt_static_msvc_test, True, "windows_x86_64"),
        ("dynamic_llvm", _crt_dynamic_llvm_test, False, "linux_x86_64"),
        ("dynamic_msvc", _crt_dynamic_msvc_test, False, "windows_x86_64"),
    ]:
        test = "{}_{}".format(name, variant)
        rule(
            name = test,
            size = "small",
            static = static,
            target_compatible_with = platform_constraints(host),
            target_under_test = target,
        )
        tests.append(test)
    native.test_suite(name = name, tests = tests)

def build_script_msvc_coverage_test(name, target):
    """Asserts Windows coverage builds the build-script C of a Rust test without ISO wide stdio."""
    _msvc_coverage_test(
        name = name,
        size = "small",
        target_compatible_with = platform_constraints("linux_x86_64"),
        target_under_test = target,
    )

def _own_compiler_impl(ctx):
    env = analysistest.begin(ctx)
    script_env = build_script_env(_run_action(env))
    for name in ["HOST_CC", "TARGET_CC"]:
        asserts.false(env, name in script_env, "cc-rs reads {} before the CC the build script sets: {}".format(name, script_env.get(name)))
    for name in ["HOST_CXX", "TARGET_CXX"]:
        asserts.true(env, name in script_env, "{} is not set".format(name))
    return analysistest.end(env)

build_script_own_compiler_test = platform_analysistest(_own_compiler_impl)

def _absolute_tool_impl(ctx):
    env = analysistest.begin(ctx)
    action = _run_action(env)
    for name in ["CC", "CXX", "AR", "HOST_CC", "HOST_CXX", "HOST_AR", "TARGET_CC", "TARGET_CXX", "TARGET_AR"]:
        asserts.equals(env, "C:/fake/bin/cl.exe", build_script_env(action).get(name), "{} is not the drive-letter tool path".format(name))
    return analysistest.end(env)

_absolute_tool_test = platform_analysistest(
    _absolute_tool_impl,
    config_settings = {"//command_line_option:extra_toolchains": [str(Label("@rules_dx//cc/tests/fixtures/external_toolchain:fake_windows_cc_toolchain"))]},
)

def build_script_absolute_tool_test(name, target):
    """Asserts a Windows drive-letter cc tool path reaches the build script without a ${pwd}/ prefix."""
    _absolute_tool_test(
        name = name,
        size = "small",
        target_compatible_with = ["@platforms//os:windows"],
        target_under_test = target,
    )
