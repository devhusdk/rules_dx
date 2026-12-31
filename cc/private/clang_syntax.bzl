"""Replays each C/C++/Objective-C compile action of a target with -fsyntax-only."""

load("@bazel_skylib//rules/directory:providers.bzl", "DirectoryInfo")
load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_helper.bzl", "cc_helper")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//cc/private:warning_copts.bzl", "CcTargetWarningsInfo")
load("//cc/private/quality:nvcc_syntax.bzl", "nvcc_argv", "nvcc_syntax_select", "nvcc_syntax_source")
load("//cc/private/toolchain:bindings.bzl", "cc_toolchain_identity", "cc_toolchain_info")
load("//cc/private/toolchain:compile_env.bzl", "cl_compile_env")
load("//cc/private/toolchain:xcode.bzl", "XCODE_REPLAY_ATTRS", "xcode_replay")
load("//config:optional_cc.bzl", "OPTIONAL_CC_TOOLCHAINS")
load("//core:cc_driver.bzl", "CL_PATH_MAP_FEATURE")
load("//core:resources.bzl", "dx_syntax_resources")
load("//core/modules:cuda.bzl", "CUDA_VERSION")
load("//core/quality:policy.bzl", "QualityPolicyInfo")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:real_core.bzl", "real_in_main_repo")
load("//core/quality:sources.bzl", "UPSTREAM_CC_CLASS_EXTENSIONS", "forwarded_upstream", "holds_workspace_source", "is_workspace_file", "language_helper_admits", "upstream_source_class")
load("//core/quality/private:native_config_impl.bzl", "DxClangTidyProfileInfo", "DxNativeConfigInfo", "bound_config_targets", "is_shipped_base", "nearest_config", "policy_config_targets")

visibility(["//cc/private/quality", "//cc/tests", "//cc/tests/fixtures/clang_tidy", "//core/quality", "//qt/tests"])

ClangSyntaxInfo = provider(
    doc = "Syntax-only replays of the compile actions of one C/C++/Objective-C target.",
    fields = {
        "compiles": "list: the replayed compile action (a Bazel Action or a header parse struct) per replay, whose argv is recomputed on read.",
        "diagnostics": "list of File: compiler stderr, one per replayed compile action.",
        "driver": "File: the compiler driver style (gnu, msvc or unknown), None without a replayed action.",
        "envs": "list of dict: the compile action environment per replayed action.",
        "inputs": "list of depset of File: the compile action inputs (plus declared headers) per replayed action.",
        "sources": "list of string: source path (execroot relative) per replayed action.",
        "statuses": "list of File: compiler exit code, one per replayed action.",
        "tidy_config": "string: path of the clang-tidy config that sources without a closer one run on, empty when none is bound.",
        "tidy_diagnostics": "list of File: clang-tidy output, one per replayed action.",
        "tidy_inputs": "list of depset of File: the clang-tidy action inputs, one per clang-tidy action.",
        "tidy_sources": "list of string: the source path of each tidy_diagnostics entry.",
        "tidy_disabled_checks": "list of string: checks turned off on top of tidy_config.",
        "tidy_unsupported": "string: why clang-tidy skips the CUDA sources of this target, or \"\".",
        "tidy_error": "string: why clang-tidy cannot run on this target, empty when a clang_tidy config is bound.",
    },
)

def staged_tidy_diagnostics(info, staged, owned):
    """Returns the clang-tidy logs of the staged sources and of sources the target does not own."""
    keep = {path: True for path in staged}
    return [
        info.tidy_diagnostics[i]
        for i in range(len(info.tidy_diagnostics))
        if info.tidy_sources[i] in keep or info.tidy_sources[i] not in owned
    ]

_SOURCE_EXTENSIONS = sorted([e for exts in UPSTREAM_CC_CLASS_EXTENSIONS.values() for e in exts])
_CLANG_SYNTAX_MNEMONICS = ["CppCompile", "ObjcCompile", "CudaCompile"]
_CUDA_VALUE_FLAGS = ["-I", "-isystem", "-iquote", "-D", "-U", "-include"]
_CUDA_PASS_THROUGH = ["-Xcompiler", "--compiler-options", "-Xcudafe"]

_CUDA_HOST_VALUE_FLAGS = ["-I", "-isystem", "-iquote", "-D", "-U", "-target"]
_CUDA_XCLANG_VALUE_FLAGS = ["-internal-isystem", "-internal-externc-isystem"]
_CUDA_HOST_FLAGS = ["-nostdinc", "-nostdinc++", "-nostdlibinc"]
_CUDA_HOST_PREFIXES = ("-I", "-D", "-U", "-isystem", "-stdlib++-isystem", "-std=", "-iquote", "--sysroot=", "-resource-dir=", "--target=")

_DROP = ["-MD", "-MMD", "-MG", "-MP", "-fcolor-diagnostics", "-fdiagnostics-color"]
_DROP_WITH_VALUE = ["-o", "-MF", "-MT", "-MQ", "--serialize-diagnostics"]
_LAYERING_FLAGS = ["-fmodules-strict-decluse", "-fmodules-decluse"]
_LAYERING_PREFIXES = ("-fmodule-map-file=", "-fmodule-name=")
_GCC_ONLY = ["-fno-canonical-system-headers", "-fcanonical-system-headers", "-fno-diagnostics-show-caret", "-fdiagnostics-color=never"]
_MSVC_DROP_PREFIXES = ("/Fo", "/Fd", "/Fe", "/Fa", "/Fp", "/Fi", "/showIncludes", "/sourceDependencies")

_MSVC_DEP_FLAGS = ["-MMD", "-MG", "-MP", "/clang:-MD", "/clang:-MMD", "/clang:-MG", "/clang:-MP"]
_MSVC_DEP_WITH_VALUE = ["-MF", "-MQ", "/clang:-MF", "/clang:-MT", "/clang:-MQ"]
_MSVC_DEP_VALUE_PREFIXES = ("-MF", "-MQ", "/clang:-MF", "/clang:-MT", "/clang:-MQ")

def _layering(arg):
    return arg in _LAYERING_FLAGS or arg.startswith(_LAYERING_PREFIXES)

def _msvc_dropped(arg):
    return ("/" + arg[1:] if arg.startswith("-") else arg).startswith(_MSVC_DROP_PREFIXES)

def _msvc_syntax_argv(argv, src, identity):
    out = []
    compiles = 0
    skip = False
    for i in range(len(argv)):
        arg = argv[i]
        if skip:
            skip = False
            continue
        if arg.startswith("@"):
            return struct(argv = [], error = "response files in copts are not supported (found " + arg + ")")
        if arg in ["/c", "-c"]:
            compiles += 1
            out.append(identity.syntax_only)
        elif arg in ["/sourceDependencies", "-sourceDependencies"] + _MSVC_DEP_WITH_VALUE:
            skip = True
        elif arg in _MSVC_DEP_FLAGS or arg.startswith(_MSVC_DEP_VALUE_PREFIXES):
            continue
        elif _msvc_dropped(arg):
            continue
        else:
            out.append(arg)
    if compiles != 1:
        return struct(argv = [], error = "expected exactly one /c in the compile command line, found " + str(compiles))
    if src not in out:
        return struct(argv = [], error = "the source " + src + " is not on the compile command line")
    return struct(argv = out + ["/diagnostics:column"], error = "")

def clang_syntax_argv(argv, src, identity):
    """Rewrites a compile command line into its -fsyntax-only form."""
    if len(argv) == 0:
        return struct(argv = [], error = "the compile action has an empty command line")
    if identity.driver == "msvc":
        return _msvc_syntax_argv(argv, src, identity)
    out = []
    compiles = 0
    skip = False
    for i in range(len(argv)):
        arg = argv[i]
        if skip:
            skip = False
            continue
        if arg.startswith("@"):
            return struct(argv = [], error = "response files in copts are not supported (found " + arg + ")")
        if arg == "-Xclang" and i + 1 < len(argv) and _layering(argv[i + 1]):
            skip = True
        elif arg == "-c":
            compiles += 1
            out.append("-fsyntax-only")
            if identity.family == "gcc":
                out.append("-c")
        elif arg in _DROP_WITH_VALUE:
            skip = True
        elif arg in _DROP or _layering(arg):
            continue
        elif arg.startswith("-MF") or arg.startswith("-MT") or arg.startswith("-MQ") or arg.startswith("-Wp,-M") or arg.startswith("--serialize-diagnostics="):
            continue
        elif arg == "-fsyntax-only":
            compiles += 1
            out.append(arg)
        else:
            out.append(arg)
    if compiles != 1:
        return struct(argv = [], error = "expected exactly one -c in the compile command line, found " + str(compiles))
    if src not in out:
        return struct(argv = [], error = "the source " + src + " is not on the compile command line")
    if identity.family == "clang":
        out += ["-fno-caret-diagnostics", "-fno-color-diagnostics"]
    elif identity.family == "gcc":
        out += ["-fno-diagnostics-show-caret", "-fdiagnostics-color=never"]
    return struct(argv = out, error = "")

def _regex_literal(path):
    return "".join(["[/\\\\]" if c == "/" else (c if c.isalnum() or c in "_-" else "\\" + c) for c in path.elems()])

def _header_filter(headers):
    """Returns the clang-tidy regex that matches the headers the target owns, or "" for none, which reports no header."""
    if not headers:
        return ""
    return "^([.][/\\\\])?(" + "|".join([_regex_literal(path) for path in headers]) + ")$"

def _config_flag(config, disabled_checks, headers = []):
    return (["--config-file=" + config] if config else []) + (["--checks=" + ",".join(["-" + check for check in disabled_checks])] if disabled_checks else []) + ["--header-filter=" + _header_filter(headers), "--use-color=false"]

_MSVC_TIDY_UNSUPPORTED = {
    "Yc": "precompiled headers",
    "Yu": "precompiled headers",
    "clr": "C++/CLI",
    "ZW": "C++/CX",
}

_CLANG_ALLOW_EMPTY_UNIT = "/clang:-Wno-empty-translation-unit"
_CL_ALLOW_EMPTY_UNIT = "/wd4206"

_CL_TO_CLANG_FLAGS = {
    "-Wall": "/W4",
    "/Wall": "/W4",
    _CL_ALLOW_EMPTY_UNIT: _CLANG_ALLOW_EMPTY_UNIT,
}

_CL_ONLY_FLAGS = ["/external:anglebrackets", "-external:anglebrackets"]

_MSVC_TIDY_DANGLING_INCLUDE_NAME_CHECKS = [
    "readability-duplicate-include",
    "modernize-deprecated-headers",
]

def _header_compilers(ctx):
    """Returns the compiler behind the tool that parses headers, keyed by that tool, which may be a wrapper that needs an environment action.env leaves out."""
    cc_toolchain = cc_toolchain_info(ctx)
    if cc_toolchain == None:
        return {}
    config = cc_common.configure_features(ctx = ctx, cc_toolchain = cc_toolchain)
    if not cc_common.action_is_enabled(feature_configuration = config, action_name = ACTION_NAMES.cpp_header_parsing):
        return {}
    return {
        cc_common.get_tool_for_action(feature_configuration = config, action_name = ACTION_NAMES.cpp_header_parsing): cc_common.get_tool_for_action(feature_configuration = config, action_name = ACTION_NAMES.cpp_compile),
    }

def _path_mapped_compilers(ctx):
    """Returns the compiler behind the script that maps its paths, keyed by that script."""
    cc_toolchain = cc_toolchain_info(ctx)
    if cc_toolchain == None:
        return {}
    config, mapped = [
        cc_common.configure_features(ctx = ctx, cc_toolchain = cc_toolchain, requested_features = requested)
        for requested in [[], [CL_PATH_MAP_FEATURE]]
    ]
    return {
        cc_common.get_tool_for_action(feature_configuration = mapped, action_name = action): cc_common.get_tool_for_action(feature_configuration = config, action_name = action)
        for action in [ACTION_NAMES.c_compile, ACTION_NAMES.cpp_compile]
    }

def cuda_include_dirs(includes, header_paths):
    """Keeps the include dirs that exist in the execroot."""
    return [
        include
        for include in includes
        if not include.startswith("bazel-out/") or any([path.startswith(include + "/") for path in header_paths])
    ]

def _msvc_tidy_argv(tidy, argv, src, identity, config, env, disabled_checks, headers):
    rewritten = clang_syntax_argv(argv, src, identity)
    if rewritten.error != "":
        return rewritten
    for arg in argv[1:]:
        if len(arg) > 1 and arg[0] in "/-":
            for prefix, capability in _MSVC_TIDY_UNSUPPORTED.items():
                if arg[1:].startswith(prefix):
                    return struct(argv = [], error = "clang-tidy does not support %s (flag %s)" % (capability, arg))
    flags = []
    dropped_src = False
    for arg in rewritten.argv[1:-1]:
        if arg == identity.syntax_only:
            continue
        if arg == src and not dropped_src:
            dropped_src = True
            continue
        if identity.family == "msvc" and arg in _CL_TO_CLANG_FLAGS:
            flags.append(_CL_TO_CLANG_FLAGS[arg])
            continue
        if identity.family == "msvc" and arg in _CL_ONLY_FLAGS:
            continue
        flags.append(arg)
    target = ["--target=" + identity.target] if identity.target else []
    imsvc = []
    if not [a for a in flags if a.startswith(("/imsvc", "-imsvc", "/winsysroot", "-winsysroot"))]:
        for key in ["INCLUDE", "EXTERNAL_INCLUDE"]:
            for path in env.get(key, "").split(";"):
                if path:
                    imsvc.append("/imsvc" + path.replace("\\", "/"))
        if imsvc:
            imsvc.append("/X")

    disabled = disabled_checks + [check for check in _MSVC_TIDY_DANGLING_INCLUDE_NAME_CHECKS if check not in disabled_checks]
    return struct(argv = [tidy] + _config_flag(config, disabled, headers) + [src, "--", "--driver-mode=cl"] + target + imsvc + flags, error = "")

def _resource_dir_flags(flags, resource_dir):
    """Returns the flag that names clang-tidy's own headers, or nothing if the flags already name a resource dir."""
    if resource_dir and not [arg for arg in flags if arg.startswith("-resource-dir")]:
        return ["-resource-dir=" + resource_dir]
    return []

def clang_tidy_argv(tidy, argv, src, identity, config = "", env = {}, resource_dir = "", disabled_checks = [], headers = []):
    """Projects a compile command line into a clang-tidy command line."""
    if identity.driver == "msvc":
        return _msvc_tidy_argv(tidy, argv, src, identity, config, env, disabled_checks, headers)
    rewritten = clang_syntax_argv(argv, src, identity)
    if rewritten.error != "":
        return rewritten
    flags = []
    dropped_src = False
    for arg in rewritten.argv[1:]:
        if arg == "-fsyntax-only":
            continue
        if identity.family == "gcc" and arg in _GCC_ONLY:
            continue
        if arg == src and not dropped_src:
            dropped_src = True
            continue
        flags.append(arg)
    if identity.family == "gcc":
        flags.append("-Wno-unknown-warning-option")
    return struct(argv = [tidy] + _config_flag(config, disabled_checks, headers) + [src, "--"] + flags + _resource_dir_flags(flags, resource_dir), error = "")

def cuda_tidy_argv(tidy, argv, src, config = "", extra_includes = [], sdk_version = "", disabled_checks = [], resource_dir = "", headers = []):
    """Projects an nvcc compile command line into a clang-tidy command line (`-x cuda`)."""
    argv = nvcc_argv(argv)
    if len(argv) == 0 or argv[0].replace("\\", "/").rpartition("/")[2] not in ["nvcc", "nvcc.exe"]:
        return struct(argv = [], error = "only nvcc compile commands can be projected into clang-tidy", unsupported = "")
    if src == "" or src not in argv:
        return struct(argv = [], error = "the source " + src + " is not on the compile command line", unsupported = "")
    root = argv[0].replace("\\", "/").rpartition("/")[0].rpartition("/")[0]

    flags = ["-x", "cuda", "--cuda-host-only", "-nocudalib", "-Wno-unknown-cuda-version", "-Wno-builtin-macro-redefined"]
    if src.endswith(".cuh"):
        flags.append("-Wno-pragma-once-outside-header")
    for include in extra_includes:
        flags += ["-isystem", include]
    if root != "":
        flags.append("--cuda-path=" + root)
    if sdk_version != "":
        flags += ["-Xclang", "-target-sdk-version=" + sdk_version]
    i = 1

    host_value = False
    for _ in range(len(argv)):
        if i >= len(argv):
            break
        arg = argv[i]
        i += 1
        if arg in _CUDA_VALUE_FLAGS and i < len(argv):
            flags += [arg, argv[i]]
            i += 1
        elif arg in ["-Xcompiler", "--compiler-options"] and i < len(argv):
            for part in argv[i].split(","):
                if host_value:
                    flags.append(part)
                    host_value = part == "-Xclang"
                elif part in _CUDA_XCLANG_VALUE_FLAGS:
                    flags += ["-Xclang", part]
                    host_value = True
                elif part.startswith("/"):
                    return struct(argv = [], error = "", unsupported = "clang-tidy does not support nvcc with an MSVC host compiler (flag %s)" % part)
                elif part in _CUDA_HOST_VALUE_FLAGS:
                    flags.append(part)
                    host_value = True
                elif part in _CUDA_HOST_FLAGS or part.startswith(_CUDA_HOST_PREFIXES):
                    flags.append(part)
            i += 1
        elif arg in _CUDA_PASS_THROUGH and i < len(argv):
            i += 1
        elif arg.startswith(("-I", "-D", "-U", "-isystem", "-iquote")) or arg.startswith(("-std=", "--std=")):
            flags.append(arg.replace("--std=", "-std=", 1))
        elif arg in ["-ccbin", "--compiler-bindir"] and i < len(argv):
            host = argv[i].replace("\\", "/").rpartition("/")[2].lower()
            if host in ["cl", "cl.exe", "clang-cl", "clang-cl.exe"]:
                return struct(argv = [], error = "", unsupported = "clang-tidy does not support nvcc with an MSVC host compiler (flag %s %s)" % (arg, argv[i]))
            i += 1
        elif arg in ["-o", "-MF", "-MT", "-arch", "-code", "-gencode", "--output-file"] and i < len(argv):
            i += 1
    return struct(argv = [tidy] + _config_flag(config, disabled_checks, headers) + [src, "--"] + flags + _resource_dir_flags(flags, resource_dir), error = "", unsupported = "")

def _failing_tidy(ctx, log, src, error):
    ctx.actions.run(
        mnemonic = "ClangTidy",
        progress_message = "clang-tidy %{label}: " + src,
        executable = helper_target(ctx.attr._capture).files_to_run,
        arguments = ["capture", "--fail", error],
        outputs = [log],
    )

def _tidy_capture(log):
    return ["capture", "--stdout", log.path, "--stderr", log.path, "--finding-exit", "1", "--expand-bazel", "--relativize", "--"]

def _syntax_command(replay):
    """Returns the compiler command line of one ClangSyntax replay."""
    argv = clang_syntax_argv(replay.action.argv, replay.src, replay.identity).argv
    return [replay.compiler] + argv[1:]

def _tidy_command(replay):
    """Returns the clang-tidy command line of one ClangTidy replay."""
    return clang_tidy_argv(replay.tidy, replay.action.argv, replay.src, replay.identity, replay.config, replay.env, replay.resource_dir, replay.disabled_checks, replay.headers).argv

def _replay_args(ctx, command, replay):
    """Returns args that keep the replayed action and build its command line on each expansion."""
    args = ctx.actions.args()
    args.add_all([replay], map_each = command)
    return args

CcHeaderLanguageInfo = provider(
    doc = "Whether the .h headers of a C/C++ target are C++ headers.",
    fields = {"cpp": "bool: the target, its upstream, a main-repo dep whose headers reach it or a direct external dep holds a C++ file, an extensionless header, a C++ standard or the tag c++."},
)

_CPP_EXTENSIONS = ["C", "H", "c++", "cc", "cpp", "cu", "cuh", "cxx", "h++", "hh", "hpp", "hxx", "ipp", "tcc"]
_CPP_STD_PREFIXES = ("-std=c++", "-std=gnu++", "--std=c++", "--std=gnu++", "/std:c++", "-std:c++")

def _literal_copts(rule, features):
    """Returns the copts of a rule that need no make variable expansion, split the way the rule splits them."""
    copts = getattr(rule.attr, "copts", [])

    # Why: the copts of a Swift library are flags of swiftc.
    if rule.kind == "swift_library" or type(copts) != "list":
        return []
    literals = [opt for opt in copts if type(opt) == "string" and "$" not in opt]

    # Why: only the rules of rules_cc have conlyopts and split copts like a shell, and objc_library does so even with no_copts_tokenization.
    if not hasattr(rule.attr, "conlyopts") or ("no_copts_tokenization" in features and rule.kind != "objc_library"):
        return literals
    tokens = []
    for opt in literals:
        cc_helper.tokenize(tokens, opt)
    return tokens

def _cpp_std_copts(rule, features):
    """Returns the copts of a rule that select a C++ standard."""
    return [opt for opt in _literal_copts(rule, features) if opt.startswith(_CPP_STD_PREFIXES)]

def _target_warnings(rule, action_name):
    """Returns the warning flags a rule sets for the language of an action, which follow all others."""
    for toolchain in getattr(rule.attr, "toolchains", []):
        if CcTargetWarningsInfo in toolchain:
            info = toolchain[CcTargetWarningsInfo]
            return info.c if action_name == ACTION_NAMES.c_compile else info.cpp
    return []

def _holds_cpp(rule, features):
    if "c++" in getattr(rule.attr, "tags", []):
        return True
    for name in ["srcs", "hdrs", "textual_hdrs"]:
        for f in getattr(rule.files, name, []):
            if f.extension in _CPP_EXTENSIONS:
                return True
            if name != "srcs" and f.extension == "" and not f.is_directory:
                return True
    return len(_cpp_std_copts(rule, features)) > 0

def _header_language_impl(_target, ctx):
    cpp = _holds_cpp(ctx.rule, ctx.features)
    for name in ["upstream", "deps"]:
        value = getattr(ctx.rule.attr, name, None)
        deps = value if type(value) == "list" else [value]
        for dep in deps:
            if type(dep) == "Target" and CcHeaderLanguageInfo in dep and dep[CcHeaderLanguageInfo].cpp:
                cpp = True
    return [CcHeaderLanguageInfo(cpp = cpp)]

def _header_language_edges(ctx):
    """Follows upstream and deps out of main-repo targets only."""
    if real_in_main_repo(ctx):
        return ["upstream", "deps"]
    return []

cc_header_language_aspect = aspect(
    implementation = _header_language_impl,
    doc = "Marks a C/C++ target whose own files, copts, tags or header-exporting deps are C++.",
    attr_aspects = _header_language_edges,
    required_providers = [CcInfo],
    provides = [CcHeaderLanguageInfo],
)

def _compile_actions(target):
    actions = getattr(target, "actions", None)
    if actions == None:
        return []
    return [action for action in actions if action.mnemonic in _CLANG_SYNTAX_MNEMONICS]

def _parses_header(action):
    """Returns whether Bazel's parse_headers feature registered the action, whose output is header.processed."""
    return any([f.extension == "processed" for f in action.outputs.to_list()])

_HEADER_EXTENSIONS = ["h", "hh", "hpp", "hxx", "h++", "H"]
TEXTUAL_EXTENSIONS = ["inc", "inl", "ipp", "tcc"]
_ASSEMBLY_EXTENSIONS = ["S", "s", "asm"]

_HEADER_LANGUAGES = {
    "c": struct(action = ACTION_NAMES.c_compile, gnu = "-xc-header", msvc = "/TC"),
    "cpp": struct(action = ACTION_NAMES.cpp_compile, gnu = "-xc++-header", msvc = "/TP"),
    "objc": struct(action = ACTION_NAMES.c_compile, gnu = "-xobjective-c-header", msvc = "/TC"),
}

def header_language_flags(class_id, identity):
    """Returns the flags that make the compiler parse a header on its own, where a header without declarations is fine."""
    language = _HEADER_LANGUAGES[class_id]
    if identity.driver != "msvc":
        return [language.gnu]
    if language.action != ACTION_NAMES.c_compile:
        return [language.msvc]
    return [language.msvc, _CL_ALLOW_EMPTY_UNIT if identity.family == "msvc" else _CLANG_ALLOW_EMPTY_UNIT]

_OBJC_KINDS = ["objc_library", "swift_library"]

def windows_resource_files(rule_files):
    """Returns the files the .rc sources of a windows_resources target include, or an empty list for another rule."""
    return rule_files.resources if hasattr(rule_files, "rc_files") and hasattr(rule_files, "resources") else []

def _compiler(ctx, cc_toolchain, context, files):
    """Returns what _compile_action needs to compile files against the headers of a compilation context."""
    return struct(
        config = cc_common.configure_features(
            ctx = ctx,
            cc_toolchain = cc_toolchain,
            requested_features = ctx.features,
            unsupported_features = ctx.disabled_features + ["parse_headers", "layering_check", "module_maps", "header_modules"],
        ),
        context = context,
        inputs = depset(files, transitive = [cc_toolchain.all_files, context.headers]),
        toolchain = cc_toolchain,
    )

def _compile_action(compiler, action_name, src, user_flags, defines):
    """Synthesizes the compile of one file that the target itself has no C or C++ compile action for."""
    context = compiler.context
    variables = cc_common.create_compile_variables(
        feature_configuration = compiler.config,
        cc_toolchain = compiler.toolchain,
        source_file = src.path,
        output_file = src.path + ".processed",
        user_compile_flags = user_flags,
        include_directories = context.includes,
        quote_include_directories = context.quote_includes,
        system_include_directories = depset(transitive = [context.system_includes, context.external_includes]),
        framework_include_directories = context.framework_includes,
        preprocessor_defines = defines,
    )
    argv = [cc_common.get_tool_for_action(feature_configuration = compiler.config, action_name = action_name)]
    argv += cc_common.get_memory_inefficient_command_line(feature_configuration = compiler.config, action_name = action_name, variables = variables)
    env = cc_common.get_environment_variables(feature_configuration = compiler.config, action_name = action_name, variables = variables)
    return struct(mnemonic = "CppCompile", argv = argv, env = env, inputs = compiler.inputs, outputs = depset())

_C_SOURCE_ACTIONS = {
    extension: action
    for class_id, action in {"c": ACTION_NAMES.c_compile, "cpp": ACTION_NAMES.cpp_compile}.items()
    for extension in UPSTREAM_CC_CLASS_EXTENSIONS[class_id]
    if extension not in _HEADER_EXTENSIONS + TEXTUAL_EXTENSIONS
}

def _csrcs_actions(ctx):
    """Synthesizes one compile per C or C++ source that another language's compiler builds with the copts of the target."""
    cc_toolchain = cc_toolchain_info(ctx)
    srcs = [f for f in getattr(ctx.rule.files, "csrcs", []) if f.is_source and is_workspace_file(f) and f.extension in _C_SOURCE_ACTIONS]
    if cc_toolchain == None or not srcs:
        return []
    context = cc_common.merge_cc_infos(direct_cc_infos = [dep[CcInfo] for dep in getattr(ctx.rule.attr, "deps", []) if CcInfo in dep]).compilation_context
    compiler = _compiler(ctx, cc_toolchain, context, ctx.rule.files.csrcs + getattr(ctx.rule.files, "extra_srcs", []))
    copts = _literal_copts(ctx.rule, ctx.features)
    return [_compile_action(compiler, _C_SOURCE_ACTIONS[src.extension], src, copts, context.defines) for src in srcs]

def _header_parse_actions(target, ctx, identity):
    """Synthesizes one compile per workspace header of a library in the language of the header, like parse_headers does in C++."""
    cc_toolchain = cc_toolchain_info(ctx)
    if cc_toolchain == None:
        return []
    resources = windows_resource_files(ctx.rule.files)
    hdrs = [
        f
        for f in getattr(ctx.rule.files, "hdrs", []) + getattr(ctx.rule.files, "srcs", []) + resources
        if f.is_source and is_workspace_file(f) and f.extension in _HEADER_EXTENSIONS
    ]
    if not hdrs:
        return []
    context = target[CcInfo].compilation_context
    compiler = _compiler(ctx, cc_toolchain, context, resources)
    defines = depset(transitive = [context.defines, context.local_defines])
    cpp = CcHeaderLanguageInfo in target and target[CcHeaderLanguageInfo].cpp
    actions = []
    for hdr in hdrs:
        class_id = "cpp" if cpp else upstream_source_class(hdr.extension)

        # Why: a header of these rules can declare Objective-C, which is an error in C. Every C header is also an Objective-C header.
        class_id = "objc" if class_id == "c" and ctx.rule.kind in _OBJC_KINDS else class_id
        language = _HEADER_LANGUAGES[class_id]
        user_flags = ctx.fragments.cpp.copts + (ctx.fragments.cpp.conlyopts + _literal_copts(ctx.rule, ctx.features) if language.action == ACTION_NAMES.c_compile else ctx.fragments.cpp.cxxopts + _cpp_std_copts(ctx.rule, ctx.features))
        actions.append(_compile_action(compiler, language.action, hdr, user_flags + _target_warnings(ctx.rule, language.action) + header_language_flags(class_id, identity), defines))
    return actions

_RULES_CUDA_TOOLCHAIN_TYPE = Label("@rules_cuda//cuda:toolchain_type")

_NvccInfo = provider(
    doc = "The nvcc of the CUDA toolchain a rules_cuda target resolved.",
    fields = {
        "all_files": "depset of File: the toolchain files nvcc needs.",
        "compiler_executable": "string: the nvcc path.",
        "sdk_version": "string: the major version of the CUDA toolkit as major.0, a release every clang knows.",
    },
)

def _nvcc_impl(target, ctx):
    if platform_common.ToolchainInfo in target:
        toolchain = target[platform_common.ToolchainInfo]
        if not hasattr(toolchain, "cuda_toolkit"):
            return []
        return [_NvccInfo(all_files = toolchain.all_files, compiler_executable = toolchain.compiler_executable, sdk_version = CUDA_VERSION.partition(".")[0] + ".0")]
    if _RULES_CUDA_TOOLCHAIN_TYPE not in ctx.rule.toolchains:
        return []
    toolchain = ctx.rule.toolchains[_RULES_CUDA_TOOLCHAIN_TYPE]
    return [toolchain[_NvccInfo]] if toolchain != None and _NvccInfo in toolchain else []

_nvcc_aspect = aspect(
    implementation = _nvcc_impl,
    doc = "Carries the nvcc of the resolved CUDA toolchain to the target, so no aspect with attributes visits the toolchain.",
    propagation_predicate = language_helper_admits("cc"),
    toolchains_aspects = [str(_RULES_CUDA_TOOLCHAIN_TYPE)],
)

def _c_header_actions(target, ctx, identity, actions):
    """Returns C compiles by header path for the headers of a C library, which Bazel's parse_headers feature parses as C++."""
    if not any([_parses_header(action) for action in actions]) or target[CcHeaderLanguageInfo].cpp:
        return {}
    return {
        clang_syntax_source(action.argv): action
        for action in _header_parse_actions(target, ctx, identity)
        if clang_syntax_source(action.argv).endswith(".h")
    }

def _cuda_header_actions(target, ctx):
    """Synthesizes one nvcc command line per CUDA header of a header-only library."""
    if _NvccInfo not in target:
        return []
    toolchain = target[_NvccInfo]
    hdrs = [
        f
        for f in getattr(ctx.rule.files, "hdrs", []) + getattr(ctx.rule.files, "srcs", [])
        if f.is_source and is_workspace_file(f) and f.extension in UPSTREAM_CC_CLASS_EXTENSIONS["cuda"]
    ]
    if not hdrs:
        return []
    context = target[CcInfo].compilation_context
    flags = ["-I" + d for d in context.includes.to_list() + context.quote_includes.to_list()]
    flags += ["-isystem" + d for d in context.system_includes.to_list() + context.external_includes.to_list()]
    flags += ["-D" + d for d in context.defines.to_list() + context.local_defines.to_list()]
    inputs = depset(transitive = [toolchain.all_files, context.headers])
    return [
        struct(mnemonic = "CudaCompile", argv = [toolchain.compiler_executable, "-c", hdr.path] + flags, env = {}, inputs = inputs, outputs = depset())
        for hdr in hdrs
    ]

def clang_syntax_source(argv):
    """Returns the translation unit of a compile command line, or "" when there is none."""
    for i in range(len(argv) - 1):
        if argv[i] in ["-c", "/c"]:
            return argv[i + 1]
    if "-fsyntax-only" in argv:
        for arg in reversed(argv):
            if not arg.startswith("-") and arg.rpartition(".")[2] in _SOURCE_EXTENSIONS:
                return arg
    return ""

_SHIPPED_TIDY = Label("//core/quality/configs/clang_tidy:config")

def _tidy_profile(attrs, policy, tidy_target):
    shipped = tidy_target == policy.bases.get("clang_tidy") or (
        "clang_tidy" not in policy.configs and tidy_target.label == _SHIPPED_TIDY
    ) or is_shipped_base(tidy_target[DxNativeConfigInfo].config)
    if not shipped:
        return None
    for hint in getattr(attrs, "aspect_hints", []):
        if DxClangTidyProfileInfo in hint:
            return hint[DxClangTidyProfileInfo]
    return None

def _source_tidy(nested, src, default):
    """Returns the clang-tidy config, its closure and the disabled checks of one source: those of the closest folder with a config, else the default."""
    near = nearest_config("clang_tidy", nested, src)
    if not near:
        return default
    return struct(config = near.path, disabled = [], files = depset([near]))

def _syntax_outputs(info):
    """Returns the output groups of a target's replays."""
    return OutputGroupInfo(
        clang_syntax = depset(info.diagnostics + info.statuses + ([info.driver] if info.driver else [])),
        clang_tidy = depset(info.tidy_diagnostics),
    )

def _clang_syntax_impl(target, ctx):
    attrs = ctx.rule.attr
    actions = _compile_actions(target)
    identity = cc_toolchain_identity(ctx)
    if len(actions) == 0:
        upstream = forwarded_upstream(attrs, ClangSyntaxInfo)
        if upstream != None:
            info = upstream[ClangSyntaxInfo]
            return [info, _syntax_outputs(info)]
        if target.label.repo_name == "":
            actions = _csrcs_actions(ctx)
        if CcInfo in target and target.label.repo_name == "":
            actions += _header_parse_actions(target, ctx, identity) + _cuda_header_actions(target, ctx)
    if len(actions) == 0:
        return []
    if target.label.repo_name != "" or not holds_workspace_source(ctx.rule.files):
        return []

    headers = depset()
    if CcInfo in target:
        context = target[CcInfo].compilation_context
        headers = depset(context.direct_private_headers, transitive = [context.headers])
    tidy = helper_target(ctx.attr._clang_tidy).files.to_list()[0]
    tidy_resources = helper_target(ctx.attr._clang_tidy_resource_dir)[DirectoryInfo]
    policy = ctx.attr._policy[QualityPolicyInfo]
    tidy_target = bound_config_targets(attrs, policy_config_targets(policy, [ctx.attr._clang_tidy_config]), str(target.label)).get("clang_tidy")
    tidy_config = ""
    tidy_closure = depset()
    tidy_error = ""
    tidy_unsupported = ""
    tidy_disabled = []
    tidy_nested = []
    if tidy_target:
        tidy_nested = tidy_target[DxNativeConfigInfo].nested
        tidy_config = tidy_target[DxNativeConfigInfo].config.path
        tidy_closure = tidy_target[DxNativeConfigInfo].closure
        profile = _tidy_profile(attrs, policy, tidy_target)
        if profile:
            tidy_config = profile.config.path
            tidy_closure = depset([profile.config])
            tidy_disabled = profile.disabled_checks
    else:
        tidy_error = "clang_syntax: %s has no clang_tidy config; bind a dx_tool_config(tool = \"clang_tidy\") or a policy with the dx base" % target.label
    default_tidy = struct(config = tidy_config, disabled = tidy_disabled, files = tidy_closure)
    owned_headers = [
        f.path
        for f in getattr(ctx.rule.files, "hdrs", []) + getattr(ctx.rule.files, "srcs", []) + getattr(ctx.rule.files, "textual_hdrs", [])
        if f.is_source and is_workspace_file(f) and f.extension in _HEADER_EXTENSIONS + TEXTUAL_EXTENSIONS + ["cuh"]
    ]
    compiles = []
    envs = []
    inputs = []
    sources = []
    diagnostics = []
    statuses = []
    tidy_diagnostics = []
    tidy_sources = []
    tidy_inputs = []
    driver = None
    toolchain_env = cl_compile_env(ctx)
    header_compilers = _header_compilers(ctx)
    path_mapped_compilers = _path_mapped_compilers(ctx)
    c_headers = _c_header_actions(target, ctx, identity, actions)
    cuda_indices = [i for i in range(len(actions)) if actions[i].mnemonic == "CudaCompile"]
    cuda_keep = [cuda_indices[j] for j in nvcc_syntax_select([actions[i].argv or [] for i in cuda_indices])]
    cuda_headers = depset()
    cuda_includes = []
    cuda_sdk_version = ""
    if cuda_keep and _NvccInfo in target:
        cuda_sdk_version = target[_NvccInfo].sdk_version
    if cuda_keep and CcInfo in helper_target(ctx.attr._cuda_tidy_headers):
        cuda_context = helper_target(ctx.attr._cuda_tidy_headers)[CcInfo].compilation_context
        cuda_headers = cuda_context.headers
        cuda_includes = cuda_include_dirs(
            cuda_context.system_includes.to_list() + cuda_context.external_includes.to_list() + cuda_context.includes.to_list(),
            [header.path for header in cuda_headers.to_list()],
        )
    for i in range(len(actions)):
        action = actions[i]
        argv = action.argv
        if argv == None:
            fail("clang_syntax: Bazel does not expose the command line of the %s action of %s" % (action.mnemonic, target.label))
        if action.mnemonic == "CudaCompile":
            if i not in cuda_keep or tidy_error:
                continue
            src = nvcc_syntax_source(list(argv))
            source_tidy = _source_tidy(tidy_nested, src, default_tidy)
            tidy_argv = cuda_tidy_argv(tidy.path, list(argv), src, source_tidy.config, cuda_includes, cuda_sdk_version, source_tidy.disabled, tidy_resources.path, owned_headers)
            if tidy_argv.unsupported:
                tidy_unsupported = tidy_argv.unsupported
                continue
            tidy_log = ctx.actions.declare_file("dx_clang_tidy/%s_%d.log" % (target.label.name, i))
            if tidy_argv.error != "":
                _failing_tidy(ctx, tidy_log, src, tidy_argv.error)
                tidy_diagnostics.append(tidy_log)
                tidy_sources.append(src)
                continue
            tidy_action_inputs = depset([tidy], transitive = [action.inputs, headers, cuda_headers, source_tidy.files, tidy_resources.transitive_files])
            tidy_inputs.append(tidy_action_inputs)
            ctx.actions.run(
                mnemonic = "ClangTidy",
                progress_message = "clang-tidy %{label}: " + src,
                executable = helper_target(ctx.attr._capture).files_to_run,
                arguments = _tidy_capture(tidy_log) + tidy_argv.argv,
                inputs = tidy_action_inputs,
                outputs = [tidy_log],
                env = action.env,
                resource_set = dx_syntax_resources,
            )
            tidy_diagnostics.append(tidy_log)
            tidy_sources.append(src)
            continue
        src = clang_syntax_source(list(argv))
        rewritten = clang_syntax_argv(list(argv), src, identity)
        if rewritten.error != "":
            fail("clang_syntax: " + str(target.label) + ": " + rewritten.error)
        stem = "%s_%d" % (target.label.name, i)
        log = ctx.actions.declare_file("dx_clang_syntax/%s.log" % stem)
        status = ctx.actions.declare_file("dx_clang_syntax/%s.exit" % stem)
        all_inputs = depset(transitive = [action.inputs, headers])
        if driver == None:
            driver = ctx.actions.declare_file("dx_clang_syntax/%s.driver" % target.label.name)
            ctx.actions.write(output = driver, content = identity.driver)
        replay = xcode_replay(ctx, action, toolchain_env | dict(action.env))
        base_env = replay.env
        requirements = replay.execution_requirements
        capture = ["--stderr", log.path, "--status", status.path, "--"]
        if identity.driver == "msvc":
            capture = ["--stdout", log.path] + capture
        ctx.actions.run(
            mnemonic = "ClangSyntax",
            progress_message = "Syntax check %{label}: " + src,
            executable = helper_target(ctx.attr._capture).files_to_run,
            arguments = ["capture"] + capture + [_replay_args(ctx, _syntax_command, struct(action = action, compiler = (header_compilers if _parses_header(action) else path_mapped_compilers).get(argv[0], argv[0]), src = src, identity = identity))],
            inputs = all_inputs,
            outputs = [log, status],
            env = base_env,
            execution_requirements = requirements,
            resource_set = dx_syntax_resources,
        )
        if not tidy_error and src.rpartition(".")[2] not in _ASSEMBLY_EXTENSIONS:
            tidy_replay = c_headers.get(src, action) if _parses_header(action) else action
            source_tidy = _source_tidy(tidy_nested, src, default_tidy)
            tidy_argv = clang_tidy_argv(tidy.path, list(tidy_replay.argv), src, identity, source_tidy.config, base_env, tidy_resources.path, source_tidy.disabled, owned_headers)
            tidy_log = ctx.actions.declare_file("dx_clang_tidy/%s.log" % stem)
            if tidy_argv.error != "":
                _failing_tidy(ctx, tidy_log, src, tidy_argv.error)
            else:
                tidy_action_inputs = depset([tidy], transitive = [tidy_replay.inputs, all_inputs, source_tidy.files, tidy_resources.transitive_files])
                tidy_inputs.append(tidy_action_inputs)
                ctx.actions.run(
                    mnemonic = "ClangTidy",
                    progress_message = "clang-tidy %{label}: " + src,
                    executable = helper_target(ctx.attr._capture).files_to_run,
                    arguments = _tidy_capture(tidy_log) + [_replay_args(ctx, _tidy_command, struct(
                        action = tidy_replay,
                        src = src,
                        identity = identity,
                        tidy = tidy.path,
                        config = source_tidy.config,
                        env = base_env,
                        resource_dir = tidy_resources.path,
                        disabled_checks = source_tidy.disabled,
                        headers = owned_headers,
                    ))],
                    inputs = tidy_action_inputs,
                    outputs = [tidy_log],
                    env = base_env,
                    execution_requirements = requirements,
                    resource_set = dx_syntax_resources,
                )
            tidy_diagnostics.append(tidy_log)
            tidy_sources.append(src)

        # The action, not a copy of its argv: Bazel already keeps the action, and a
        # retained argv copy costs every compile its whole command line in memory.
        compiles.append(action)
        envs.append(base_env)
        inputs.append(all_inputs)
        sources.append(src)
        diagnostics.append(log)
        statuses.append(status)
    info = ClangSyntaxInfo(compiles = compiles, envs = envs, inputs = inputs, sources = sources, diagnostics = diagnostics, driver = driver, statuses = statuses, tidy_config = tidy_config, tidy_diagnostics = tidy_diagnostics, tidy_sources = tidy_sources, tidy_disabled_checks = tidy_disabled, tidy_error = tidy_error, tidy_inputs = tidy_inputs, tidy_unsupported = tidy_unsupported)
    return [info, _syntax_outputs(info)]

clang_syntax_aspect = aspect(
    implementation = _clang_syntax_impl,
    doc = "Replays the compile actions of a C/C++/Objective-C target with -fsyntax-only.",
    attr_aspects = ["upstream"],
    propagation_predicate = language_helper_admits("cc"),
    fragments = ["cpp"],
    requires = [
        _nvcc_aspect,
        cc_header_language_aspect,
    ],
    toolchains = OPTIONAL_CC_TOOLCHAINS,
    attrs = XCODE_REPLAY_ATTRS | {
        "_policy": attr.label(
            default = "//config:workspace",
            providers = [QualityPolicyInfo],
        ),
        "_clang_tidy": helper_attr("clang_tidy"),
        "_clang_tidy_config": attr.label(default = "//config:config_clang_tidy"),
        "_clang_tidy_resource_dir": helper_attr("clang_tidy_resource_dir"),
        "_cuda_tidy_headers": helper_attr("cuda_tidy_headers", cfg = "target"),
        "_capture": helper_attr("capture"),
    },
)
