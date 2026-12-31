"""Replays each CUDA compile action of a target up to nvcc's -cuda stage."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core:resources.bzl", "dx_heavy_resources")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "forwarded_upstream", "language_helper_admits")

visibility(["//cc/...", "//cuda/tests"])

NvccSyntaxInfo = provider(
    doc = "Front-end-only replays of the CudaCompile actions of one CUDA target.",
    fields = {
        "diagnostics": "list of File: nvcc stderr, one per replayed compile action.",
        "skipped": "string: why the target's command lines cannot be replayed, or \"\".",
        "sources": "list of string: source path (execroot relative) per replayed action.",
        "statuses": "list of File: nvcc exit code, one per replayed action.",
    },
)

_MNEMONICS = ["CudaCompile"]
_HEADERS_ONLY_SOURCE = Label("//cuda/private/toolchain:empty_cu")

_PHASES = ["-dc", "-dw", "-E", "-cuda", "-ptx", "-cubin", "-fatbin", "-dlink", "-lib", "-link", "-run", "--device-c", "--device-w", "--preprocess", "--ptx", "--cubin", "--fatbin", "--device-link", "--lib", "--link", "--run", "--cuda", "--compile"]
_NULL_DEVICE = {"nvcc": "/dev/null", "nvcc.exe": "NUL"}
_OUTPUT = ["-o", "--output-file"]
_DROP = ["-MD", "-MMD", "-keep", "--keep", "-save-temps", "--save-temps", "--generate-dependencies-with-compile", "--generate-nonsystem-dependencies-with-compile"]
_DROP_WITH_VALUE = ["-MF", "-MT", "-keep-dir", "--keep-dir", "--dependency-output"]

def nvcc_argv(argv):
    """Returns the nvcc command line of a CUDA action, without the launcher that runs it for cl.exe."""
    argv = list(argv)
    return argv[argv.index("--") + 1:] if "--" in argv else argv

def nvcc_syntax_argv(argv, src):
    """Rewrites an nvcc compile command line so it stops after the front end (-cuda)."""
    command = list(argv)
    argv = nvcc_argv(command)
    if len(argv) == 0:
        return struct(argv = [], error = "the compile action has an empty command line")
    program = argv[0].replace("\\", "/").rpartition("/")[2]
    if program not in _NULL_DEVICE:
        return struct(argv = [], error = "only nvcc compile commands are supported (found " + argv[0] + ")")
    null_device = _NULL_DEVICE[program]
    out = command[:len(command) - len(argv)]
    compiles = 0
    skip = False
    set_output = False
    for arg in argv:
        if skip:
            skip = False
            if set_output:
                set_output = False
                out.append(null_device)
            continue
        if arg.startswith("@") or arg in ["-optf", "--options-file"] or arg.startswith("--options-file="):
            return struct(argv = [], error = "params and options files are not supported (found " + arg + ")")
        if arg in _PHASES:
            return struct(argv = [], error = "the compile command line already selects another nvcc phase (found " + arg + ")")
        if arg == "-c":
            compiles += 1
            out.append("-cuda")
        elif arg in _OUTPUT:
            out.append(arg)
            skip = True
            set_output = True
        elif arg.startswith("--output-file="):
            out.append("--output-file=" + null_device)
        elif arg in _DROP_WITH_VALUE:
            skip = True
        elif arg in _DROP:
            continue
        elif arg.startswith("--dependency-output=") or arg.startswith("--keep-dir="):
            continue
        else:
            out.append(arg)
    if compiles != 1:
        return struct(argv = [], error = "expected exactly one -c in the compile command line, found " + str(compiles))
    if src not in out:
        return struct(argv = [], error = "the source " + src + " is not on the compile command line")
    return struct(argv = out, error = "")

def nvcc_syntax_source(argv):
    """Returns the translation unit of an nvcc compile command line (the argument after -c), or ""."""
    for i in range(len(argv) - 1):
        if argv[i] == "-c":
            return argv[i + 1]
    return ""

def _is_pic(argv):
    for i in range(len(argv)):
        if argv[i] == "-fPIC" or (argv[i] == "-Xcompiler" and i + 1 < len(argv) and argv[i + 1] == "-fPIC"):
            return True
    return False

def nvcc_syntax_select(argvs):
    """Returns the indices of one command line per translation unit, in first-seen order."""
    chosen = {}
    order = []
    for i in range(len(argvs)):
        src = nvcc_syntax_source(list(argvs[i]))
        if src not in chosen:
            chosen[src] = i
            order.append(src)
        elif _is_pic(argvs[chosen[src]]) and not _is_pic(argvs[i]):
            chosen[src] = i
    return [chosen[src] for src in order]

def _compile_actions(target, srcs):
    """Returns the CUDA compiles of the target, without the empty source a library of only headers compiles on Windows."""
    placeholders = [f.path for f in srcs if f.owner == _HEADERS_ONLY_SOURCE]
    return [
        action
        for action in getattr(target, "actions", None) or []
        if action.mnemonic in _MNEMONICS and nvcc_syntax_source(list(action.argv or [])) not in placeholders
    ]

def _nvcc_syntax_impl(target, ctx):
    attrs = ctx.rule.attr
    actions = _compile_actions(target, getattr(ctx.rule.files, "srcs", []))
    if len(actions) == 0:
        upstream = forwarded_upstream(attrs, NvccSyntaxInfo)
        if upstream == None:
            return []
        info = upstream[NvccSyntaxInfo]
        return [info, OutputGroupInfo(nvcc_syntax = depset(info.diagnostics + info.statuses))]
    if target.label.repo_name != "":
        return []

    headers = depset()
    if CcInfo in target:
        context = target[CcInfo].compilation_context
        headers = depset(context.direct_private_headers, transitive = [context.headers])
    sources = []
    diagnostics = []
    statuses = []
    for i in nvcc_syntax_select([a.argv or [] for a in actions]):
        action = actions[i]
        argv = action.argv
        if argv == None:
            fail("nvcc_syntax: Bazel does not expose the command line of the %s action of %s" % (action.mnemonic, target.label))
        src = nvcc_syntax_source(list(argv))
        rewritten = nvcc_syntax_argv(list(argv), src)
        if rewritten.error != "":
            return [NvccSyntaxInfo(skipped = rewritten.error, sources = [], diagnostics = [], statuses = [])]
        stem = "%s_%d" % (target.label.name, i)
        log = ctx.actions.declare_file("dx_nvcc_syntax/%s.log" % stem)
        status = ctx.actions.declare_file("dx_nvcc_syntax/%s.exit" % stem)
        all_inputs = depset(transitive = [action.inputs, headers])
        ctx.actions.run(
            mnemonic = "NvccSyntax",
            progress_message = "CUDA front-end check %{label}: " + src,
            executable = helper_target(ctx.attr._capture).files_to_run,
            arguments = ["capture", "--stdout", log.path, "--stderr", log.path, "--status", status.path, "--expand-bazel", "--relativize", "--"] + rewritten.argv,
            inputs = all_inputs,
            outputs = [log, status],
            env = action.env,
            resource_set = dx_heavy_resources,
        )
        sources.append(src)
        diagnostics.append(log)
        statuses.append(status)
    return [
        NvccSyntaxInfo(skipped = "", sources = sources, diagnostics = diagnostics, statuses = statuses),
        OutputGroupInfo(nvcc_syntax = depset(diagnostics + statuses)),
    ]

nvcc_syntax_aspect = aspect(
    implementation = _nvcc_syntax_impl,
    doc = "Replays the CudaCompile actions of a CUDA target up to nvcc's -cuda stage.",
    attr_aspects = ["upstream"],
    propagation_predicate = language_helper_admits("cc"),
    attrs = {
        "_capture": helper_attr("capture"),
    },
)
