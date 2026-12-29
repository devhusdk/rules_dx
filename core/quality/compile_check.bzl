"""Replays the compile actions of a Fortran, D, Haskell, OCaml, Swift or Zig target in a check-only form."""

load("//core:resources.bzl", "dx_syntax_resources")
load("//core/quality:family_hooks.bzl", "LISTED_ONLY", "included_reason", "runs", "stage", "without", "without_attributes")
load("//core/quality:fortran_flags.bzl", "MODULE_FLAG_FORMAT")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:real_core.bzl", "real_context", "real_in_main_repo")
load("//core/quality:sources.bzl", "language_helper_admits", "single_target")

visibility(["//core/...", "//d/...", "//fortran/...", "//haskell/...", "//ocaml/...", "//swift/...", "//zig/..."])

CompileCheckInfo = provider(
    doc = "Check-only replays of the compile actions of one target.",
    fields = {
        "diagnostics": "list of File: compiler stderr, one per replayed compile action.",
        "hidden_modules": "list of string: the modules of a Haskell library that no other target can import; empty for other targets.",
        "main_function": "string: the entry point of a Haskell binary or test; empty for other targets.",
        "scratch": "list of File: the directory each replayed Haskell action wrote its .hie files to; empty for other tools.",
        "skipped": "string: why nothing was replayed and what to change, empty when something was.",
        "sources": "list of string: the first source path (execroot relative) per replayed action.",
        "statuses": "list of File: compiler exit code, one per replayed action.",
        "tool": "string: the quality tool id the logs belong to (flang, ghc, ldc, ocaml, swiftc or zig).",
    },
)

_MODULE_PREFIX = MODULE_FLAG_FORMAT.partition("{}")[0]

_LDC_DROP_PREFIXES = ["-of", "-od", "-op", "-H", "-X", "-D", "-deps", "-makedeps", "-mixin", "-ftime-trace", "-cov"]
_LDC_DROP = ["-c", "-lib", "-shared", "-oq", "-cov"]

def _fail(message):
    return struct(argv = [], error = message, source = "", staged = [])

def flang_check_argv(argv, scratch):
    """Rewrites a flang compile command line into its -fsyntax-only form."""
    if len(argv) == 0:
        return _fail("the compile action has an empty command line")
    out = []
    compiles = 0
    source = ""
    modules = 0
    skip = False
    take_source = False
    for arg in argv:
        if skip:
            skip = False
            continue
        if arg.startswith("@"):
            return _fail("params files are not supported (found " + arg + ")")
        if take_source:
            take_source = False
            source = arg
            out.append(arg)
        elif arg == "-c":
            compiles += 1
            take_source = True
            out.append("-fsyntax-only")
        elif arg == "-o":
            skip = True
        elif arg.startswith(_MODULE_PREFIX) and len(arg) > len(_MODULE_PREFIX):
            modules += 1
            out.append(_MODULE_PREFIX + scratch)
        else:
            out.append(arg)
    if compiles != 1:
        return _fail("expected exactly one -c in the compile command line, found " + str(compiles))
    if source == "" or source.startswith("-"):
        return _fail("the compile command line names no source after -c")
    if modules == 0:
        out.append(_MODULE_PREFIX + scratch)
    return struct(argv = out, error = "", source = source)

def ldc_check_argv(argv, scratch):
    """Rewrites an ldc/ldmd2 compile command line so it type-checks and writes nothing."""
    _ = scratch
    if len(argv) == 0:
        return _fail("the compile action has an empty command line")
    out = [argv[0]]
    source = ""
    for arg in argv[1:]:
        if arg.startswith("@"):
            return _fail("params files are not supported (found " + arg + ")")
        if arg in _LDC_DROP:
            continue
        if arg.startswith("-") and arg != "-o-" and [p for p in _LDC_DROP_PREFIXES if arg.startswith(p)] and not arg.startswith("-debug") and not arg.startswith("-defaultlib") and not arg.startswith("-dip"):
            continue
        if not arg.startswith("-") and arg.endswith((".d", ".di")) and source == "":
            source = arg
        out.append(arg)
    if source == "":
        return _fail("the compile command line names no D source")
    return struct(argv = out + ["-o-", "-verror-style=gnu", "-vcolumns"], error = "", source = source)

def zig_check_argv(argv, scratch):
    """Rewrites a zig build-exe/build-lib/test command line so it type-checks and emits nothing."""
    _ = scratch
    if len(argv) < 2:
        return _fail("the compile action has no zig subcommand")
    out = []
    source = ""
    has_no_emit = False
    for arg in argv:
        if arg.startswith("@"):
            return _fail("params files are not supported (found " + arg + ")")
        if arg == "-fno-emit-bin":
            has_no_emit = True
        elif arg.startswith("-femit-"):
            continue
        elif arg.startswith("-M") and "=" in arg and arg.endswith(".zig"):
            arg = arg.replace("=/proc/self/cwd/", "=", 1)
            if source == "":
                source = arg.partition("=")[2]
        elif not arg.startswith("-") and arg.endswith(".zig") and source == "":
            source = arg
        out.append(arg)
    if source == "":
        return _fail("the compile command line names no Zig source")
    if not has_no_emit:
        out.append("-fno-emit-bin")
    return struct(argv = out, error = "", source = source)

_SWIFTC_DROP = ["-emit-object", "-enable-batch-mode", "-whole-module-optimization", "-wmo", "-index-ignore-system-modules", "-color-diagnostics", "-emit-module", "-emit-library", "-static"]

_SWIFTC_DROP_WITH_VALUE = ["-output-file-map", "-emit-module-path", "-emit-const-values-path", "-index-store-path", "-emit-module-interface-path", "-emit-objc-header-path", "-emit-private-module-interface-path", "-emit-module-source-info-path", "-num-threads", "-o"]

_SWIFTC_FRONTEND_DROP = ["-const-gather-protocols-file", "-color-diagnostics"]

_SWIFTC_WRAPPED_DROP = ["macro-expansion-dir=", "emit-swift-const-values", "enable-incremental-file-hashing"]

def swiftc_check_argv(argv, scratch):
    """Rewrites a rules_swift worker command line (worker, swiftc, flags) into a swiftc -typecheck replay."""
    _ = scratch
    if len(argv) < 2:
        return _fail("the compile action has no swiftc command")
    if not _basename(argv[1]).startswith("swiftc"):
        return _fail("expected the swift worker to wrap swiftc, found " + argv[1])
    out = argv[:2]
    source = ""
    i = 2
    for _step in range(len(argv)):
        if i >= len(argv):
            break
        arg = argv[i]
        i += 1
        if arg.startswith("@"):
            return _fail("params files are not supported (found " + arg + ")")
        if arg in _SWIFTC_DROP:
            continue
        if arg in _SWIFTC_DROP_WITH_VALUE:
            i += 1
            continue
        if arg == "-Xfrontend" and i < len(argv) and argv[i] in _SWIFTC_FRONTEND_DROP:
            i += 1
            if argv[i - 1] == "-const-gather-protocols-file":
                i += 2
            continue
        if arg.startswith("-Xwrapped-swift=") and [p for p in _SWIFTC_WRAPPED_DROP if arg[len("-Xwrapped-swift="):].lstrip("-").startswith(p)]:
            continue
        if not arg.startswith("-") and arg.endswith(".swift"):
            if source == "":
                source = arg
        out.append(arg)
    if source == "":
        return _fail("the compile command line names no Swift source")
    return struct(argv = out + ["-typecheck"], error = "", source = source)

_GHC_FLAGS = ["-fno-code", "-fdiagnostics-as-json", "-fwrite-ide-info"]

_GHC_DIRS = ["-odir", "-hidir", "-stubdir", "-hiedir", "-hpcdir", "-dumpdir"]

def ghc_check_argv(argv, scratch):
    """Rewrites a rules_haskell ghc_wrapper command line into a check-only replay."""
    if len(argv) != 3:
        return _fail("expected the ghc wrapper with two flag files, found %d arguments" % len(argv))
    if argv[2].startswith("@"):
        return _fail("the persistent worker is not supported (found " + argv[2] + ")")
    if scratch == "":
        return _fail("the Haskell replay needs a scratch directory")
    options = ["--append", "2", scratch + "/extra_args"]
    for flag in _GHC_FLAGS:
        options += ["--line", flag]
    for flag in _GHC_DIRS:
        options += ["--line", flag, "--line", scratch]
    return struct(argv = argv, options = options, error = "", source = "")

_OCAML_DROP = ["-bin-annot", "-annot", "-c"]

_OCAML_VALUE_FLAGS = ["-w", "-warn-error"]

_OCAML_FLAGS = ["-stop-after", "typing", "-error-style", "short", "-color", "never"]

def _basename(path):
    return path.rpartition("/")[2]

def ocaml_check_argv(argv, scratch):
    """Rewrites an ocamlc or ocamlopt compile command line into its check-only form."""
    if len(argv) == 0:
        return _fail("the compile action has an empty command line")
    launcher = []
    common = []
    impl = ""
    intf = ""
    output = ""
    compiles = 0
    take = ""
    previous = ""
    for arg in argv[1:]:
        value_of = previous
        previous = arg
        if take != "":
            if take == "-o":
                output = arg
            elif take == "-impl":
                impl = arg
            elif take == "-intf":
                intf = arg
            take = ""
            continue
        if arg.startswith("@") and value_of not in _OCAML_VALUE_FLAGS:
            return _fail("params files are not supported (found " + arg + ")")
        if arg in ["-o", "-impl", "-intf"]:
            take = arg
        elif arg.startswith("--env="):
            launcher.append(arg)
        elif arg == "-c":
            compiles += 1
        elif arg in _OCAML_DROP:
            continue
        elif arg.endswith(".ml") or arg.endswith(".mli"):
            return _fail("the source " + arg + " has no -impl or -intf")
        else:
            common.append(arg)
    if take != "":
        return _fail("the compile action ends with " + take)
    if compiles != 1:
        return _fail("expected exactly one -c in the compile action")
    if scratch == "":
        return _fail("the OCaml replay needs a scratch directory")
    if (impl == "") == (intf == "") or output == "":
        return _fail("the compile action has an unsupported shape (-impl: %s, -intf: %s, -o: %s)" % (impl, intf, output))
    source = impl or intf
    check = [argv[0]] + launcher + _OCAML_FLAGS + common + ["-c", "-impl" if impl else "-intf", source, "-o", scratch + "/" + _basename(output)]
    return struct(argv = check, error = "", source = source, staged = [source])

def _interface_dir(file):
    return file.dirname if file.extension == "cmi" else None

def ocaml_aliases(staged, owned):
    """Maps staged source paths in compiler messages back to the files a target owns."""
    out = []
    for path in staged:
        if path in owned:
            continue
        for candidate in owned:
            if candidate.endswith(".mli") == path.endswith(".mli"):
                out.append((path, candidate))
                break
    return out

def replay_requirements(argv):
    """Returns the execution requirements a replay of the command line argv needs."""

    # Why: action.execution_info has the requirement also for an action that Bazel maps only when it runs, because inputs share a mapped path. The paths in the command line of that action exist only in a replay that is not mapped.
    return {"supports-path-mapping": ""} if any(["bazel-out/cfg/" in arg for arg in argv]) else {}

def zig_replayable(argv):
    """Whether a Zig action compiles a root module; relink actions (e.g. bc to .a) do not."""
    for arg in argv or []:
        if arg.startswith("-M") and "=" in arg and arg.endswith(".zig"):
            return True
        if not arg.startswith("-") and arg.endswith(".zig"):
            return True
    return False

_SPECS = {
    "CompileOCamlModule": struct(tool = "ocaml", rewrite = ocaml_check_argv, scratch = "private"),
    "CompileOcamlSignature": struct(tool = "ocaml", rewrite = ocaml_check_argv, scratch = "private"),
    "Dcompile": struct(tool = "ldc", rewrite = ldc_check_argv, scratch = ""),
    "FortranCompile": struct(tool = "flang", rewrite = flang_check_argv, scratch = "private"),
    "HaskellBuildBinary": struct(tool = "ghc", rewrite = ghc_check_argv, scratch = "tree"),
    "HaskellBuildLibrary": struct(tool = "ghc", rewrite = ghc_check_argv, scratch = "tree"),
    "SwiftCompile": struct(tool = "swiftc", rewrite = swiftc_check_argv, scratch = ""),
    "ZigBuildExe": struct(tool = "zig", rewrite = zig_check_argv, scratch = ""),
    "ZigBuildLib": struct(tool = "zig", rewrite = zig_check_argv, scratch = ""),
    "ZigBuildSharedLib": struct(tool = "zig", rewrite = zig_check_argv, scratch = ""),
    "ZigBuildStaticLib": struct(tool = "zig", rewrite = zig_check_argv, scratch = ""),
    "ZigBuildTest": struct(tool = "zig", rewrite = zig_check_argv, scratch = ""),
}

COMPILE_CHECK_TOOLS = sorted({spec.tool: True for spec in _SPECS.values()}.keys())

_LINKED_FORTRAN_KINDS = ["cc_binary", "cc_test"]

def _forwarded(info):
    return [info, OutputGroupInfo(compile_check = depset(info.diagnostics + info.statuses))]

def _compile_check_impl(target, ctx):
    if target.label.repo_name != "":
        return []
    attrs = ctx.rule.attr

    actions = [a for a in getattr(target, "actions", []) if a.mnemonic in _SPECS and (_SPECS[a.mnemonic].tool != "zig" or zig_replayable(a.argv))]
    ppx = getattr(attrs, "ppx", None)
    if ppx != None and any([_SPECS[a.mnemonic].tool == "ocaml" for a in actions]):
        reason = "the check cannot run the ppx rewriter %s; move code that does not need it to a module without ppx" % str(ppx.label).replace("@@//", "//")
        return [CompileCheckInfo(diagnostics = [], hidden_modules = [], main_function = "", scratch = [], skipped = reason, sources = [], statuses = [], tool = "ocaml")]
    if len(actions) == 0:
        upstream = None
        if hasattr(attrs, "checked_upstream"):
            upstream = single_target(attrs.checked_upstream)
        elif hasattr(attrs, "upstream"):
            upstream = single_target(attrs.upstream)
        elif ctx.rule.kind in _LINKED_FORTRAN_KINDS:
            for dep in getattr(attrs, "deps", []):
                if dep.label.name == target.label.name + "_fortran" and CompileCheckInfo in dep:
                    upstream = dep
        if upstream == None or CompileCheckInfo not in upstream:
            return []
        return _forwarded(upstream[CompileCheckInfo])

    tool = _SPECS[actions[0].mnemonic].tool
    diagnostics = []
    statuses = []
    sources = []
    scratch_dirs = []
    for i in range(len(actions)):
        action = actions[i]
        spec = _SPECS[action.mnemonic]
        argv = action.argv
        if argv == None:
            fail("compile_check: Bazel does not expose the command line of the %s action of %s" % (action.mnemonic, target.label))
        stem = "%s_%d" % (target.label.name, i)
        log = ctx.actions.declare_file("dx_compile_check/%s.log" % stem)
        status = ctx.actions.declare_file("dx_compile_check/%s.exit" % stem)
        outputs = []
        options = []
        scratch = ""
        if spec.scratch == "tree":
            scratch_dir = ctx.actions.declare_directory("dx_compile_check/%s.scratch" % stem)
            outputs.append(scratch_dir)
            scratch_dirs.append(scratch_dir)
            scratch = scratch_dir.path
        elif spec.scratch == "private":
            scratch = "%s/%s.scratch" % (log.dirname, stem)
            options = ["--scratch", scratch]
        rewritten = spec.rewrite(list(argv), scratch)
        if rewritten.error != "":
            fail("compile_check: " + str(target.label) + ": " + rewritten.error)
        outs = ctx.actions.args()
        outs.add_all([log, status])
        command = options + getattr(rewritten, "options", [])
        source = rewritten.source
        if spec.tool == "ghc":
            srcs = [f.path for f in ctx.rule.files.srcs if f.path.endswith((".hs", ".hsc", ".lhs"))]
            if len(srcs) == 0:
                fail("compile_check: " + str(target.label) + ": no .hs, .hsc or .lhs source")
            source = srcs[0]
        if spec.tool == "ocaml":
            files = ctx.rule.files
            owned = [f.path for f in getattr(files, "main", []) + getattr(files, "sig", []) + getattr(files, "src", []) if f.path.endswith(".ml") or f.path.endswith(".mli")]
            for pair in ocaml_aliases(rewritten.staged, owned):
                command += ["--alias", pair[0], pair[1]]
        command += ["--"] + rewritten.argv
        if spec.tool == "ocaml":
            # Why: the command line that Bazel shows an aspect names a directory output once, while the compile names each folder in it that has an interface.
            folders = ctx.actions.args()
            folders.add_all(action.inputs, before_each = "-I", map_each = _interface_dir, uniquify = True)
            command.append(folders)
        ctx.actions.run(
            mnemonic = "CompileCheck",
            progress_message = "Check %{label}: " + source,
            executable = helper_target(ctx.attr._dx).files_to_run,
            arguments = ["compile_check", outs] + command,
            inputs = action.inputs,
            outputs = outputs + [log, status],
            env = action.env,
            execution_requirements = replay_requirements(argv),
            resource_set = dx_syntax_resources,
        )
        diagnostics.append(log)
        statuses.append(status)
        sources.append(source)
    return _forwarded(CompileCheckInfo(
        diagnostics = diagnostics,
        hidden_modules = getattr(attrs, "hidden_modules", []),
        main_function = getattr(attrs, "main_function", ""),
        skipped = "",
        sources = sources,
        scratch = scratch_dirs,
        statuses = statuses,
        tool = tool,
    ))

def _compile_check_edges(ctx):
    """Follows deps only from the cc_binary or cc_test that links a fortran_binary or fortran_test library."""
    if ctx.rule.qualified_kind.rule_name in _LINKED_FORTRAN_KINDS:
        return ["upstream", "deps"]
    return ["checked_upstream", "upstream"]

_cc_admits = language_helper_admits("cc")

def _admits(ctx):
    return real_in_main_repo(ctx) and _cc_admits(ctx)

compile_check_aspect = aspect(
    implementation = _compile_check_impl,
    doc = "Replays the Fortran, D, Haskell, OCaml, Swift and Zig compile actions of a target without producing outputs.",
    attr_aspects = _compile_check_edges,
    propagation_predicate = _admits,
    attrs = {
        "_dx": helper_attr("compile_check"),
    },
)

def compile_check_hook(tool, unchecked = LISTED_ONLY, included = None):
    """Returns the context hook that hands the replay logs of the tool to the runner; unchecked is the reason a target without a replay gives, included the attribute whose files the replay reads but does not compile."""

    def _hook(target, ctx, resolved, _capability, _what, _shared):
        notes = []
        if included != None:
            resolved, notes = without_attributes(ctx.rule.files, resolved, tool, [included], ["srcs"], included_reason(included))
            if not runs(resolved, tool):
                return real_context(resolved = resolved, notes = notes)
        if CompileCheckInfo not in target or target[CompileCheckInfo].tool != tool:
            return without(resolved, tool, unchecked, notes)
        info = target[CompileCheckInfo]
        if info.skipped:
            return without(resolved, tool, info.skipped, notes)
        tool_files = []
        inputs = []
        for i in range(len(info.diagnostics)):
            inputs.append(info.diagnostics[i])
            stem = info.diagnostics[i].basename.rpartition(".")[0]
            stage(tool_files, inputs, "dx-compile-check/" + stem + "/exit", info.statuses[i])
        return real_context(resolved = resolved, notes = notes, upstream = info.diagnostics, late_tool_files = tool_files, late_inputs = inputs)

    return _hook
