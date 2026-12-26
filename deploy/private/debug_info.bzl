"""Splits and pairs debug info with a binary."""

load("@rules_cc//cc:find_cc_toolchain.bzl", "CC_TOOLCHAIN_TYPE")
load("//core:native_coverage.bzl", "dx_native_coverage_toolchains", "dx_optional_cc_toolchain", "dx_toolchain_tool")
load("//core:platform_key.bzl", "exe_name")
load("//core:wrapper.bzl", "dx_language_kwargs")
load("//core/platforms:limits.bzl", "limit_by_os")

visibility(["//deploy/private/symbols/fixture"])

def _split_impl(ctx):
    cc_toolchain = dx_optional_cc_toolchain(ctx)
    toolchain_objcopy = dx_toolchain_tool(cc_toolchain, "llvm-objcopy")
    objcopy = toolchain_objcopy or ctx.executable._llvm_objcopy
    stripped = ctx.actions.declare_file(ctx.label.name)
    debug = ctx.actions.declare_file(ctx.label.name + ".debug")
    manifest = ctx.actions.declare_file(ctx.label.name + ".symbols.json")
    ctx.actions.run(
        executable = ctx.executable._dx,
        arguments = [
            "symbols_split",
            "--objcopy",
            objcopy.path,
            "--in",
            ctx.executable.binary.path,
            "--stripped",
            stripped.path,
            "--debug",
            debug.path,
            "--manifest",
            manifest.path,
        ],
        inputs = [ctx.executable.binary],
        tools = [objcopy],
        outputs = [stripped, debug, manifest],
        mnemonic = "DxSplitDebugInfo",
        toolchain = CC_TOOLCHAIN_TYPE if toolchain_objcopy else None,
        progress_message = "Splitting debug info of %{label}",
    )
    return [
        DefaultInfo(files = depset([stripped]), executable = stripped),
        OutputGroupInfo(symbols = depset([debug, manifest])),
    ]

_split = rule(
    implementation = _split_impl,
    doc = "Writes a stripped binary, a debug file and a symbols manifest.",
    attrs = {
        "binary": attr.label(
            doc = "The cc_binary to split.",
            executable = True,
            cfg = "target",
            mandatory = True,
        ),
        "_llvm_objcopy": attr.label(
            default = Label("@llvm//tools:llvm-objcopy"),
            executable = True,
            allow_files = True,
            cfg = "exec",
        ),
        "_dx": attr.label(
            default = Label("@dx_prebuilt//dx:symbols_split"),
            executable = True,
            cfg = "exec",
        ),
    },
    toolchains = dx_native_coverage_toolchains(),
    fragments = ["cpp"],
    executable = True,
)

def split_debug_info(name, binary, **kwargs):
    """Splits the debug info of a Linux cc_binary; build the symbols output group to get it."""
    _split(name = name, binary = binary, **dx_language_kwargs(kwargs, compatible_with = limit_by_os("cc_split_debug_info")))

_DSYM_FLAG = "//command_line_option:apple_generate_dsym"

def _dsym_transition_impl(_settings, _attr):
    return {_DSYM_FLAG: True}

_dsym_transition = transition(
    implementation = _dsym_transition_impl,
    inputs = [],
    outputs = [_DSYM_FLAG],
)

def _dsym_pair_impl(ctx):
    binary_target = ctx.attr.binary[0]
    binary = ctx.executable.binary
    dsyms = getattr(binary_target[OutputGroupInfo], "dsyms", None)
    if dsyms == None or len(dsyms.to_list()) != 1:
        fail("%s did not produce one dSYM bundle; the dsym binary must be a macOS cc_binary" % binary_target.label)
    bundle = dsyms.to_list()[0]
    dsymutil = ctx.executable._dsymutil
    manifest = ctx.actions.declare_file(ctx.label.name + ".dsym.json")
    ctx.actions.run(
        executable = ctx.executable._dx,
        arguments = [
            "symbols_dsym",
            "--dsymutil",
            dsymutil.path,
            "--in",
            binary.path,
            "--bundle",
            bundle.path,
            "--manifest",
            manifest.path,
        ],
        inputs = [binary, bundle],
        tools = [dsymutil],
        outputs = [manifest],
        mnemonic = "DxDsym",
        progress_message = "Pairing the dSYM of %{label}",
    )
    executable = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.symlink(output = executable, target_file = binary, is_executable = True)
    return [
        DefaultInfo(
            files = depset([executable]),
            executable = executable,
            runfiles = binary_target[DefaultInfo].default_runfiles,
        ),
        OutputGroupInfo(symbols = depset([bundle, manifest])),
    ]

_dsym_pair = rule(
    implementation = _dsym_pair_impl,
    doc = "Pairs a macOS cc_binary with the dSYM its link wrote; the dSYM stays in the symbols group.",
    attrs = {
        "binary": attr.label(
            doc = "The cc_binary whose dSYM is kept. Built with apple_generate_dsym.",
            executable = True,
            cfg = _dsym_transition,
            mandatory = True,
        ),
        "_dsymutil": attr.label(
            default = Label("@llvm//tools:dsymutil"),
            allow_single_file = True,
            executable = True,
            cfg = "exec",
        ),
        "_dx": attr.label(
            default = Label("@dx_prebuilt//dx:symbols_dsym"),
            executable = True,
            cfg = "exec",
        ),
        "_allowlist_function_transition": attr.label(
            default = Label("@bazel_tools//tools/allowlists/function_transition_allowlist"),
        ),
    },
    executable = True,
)

def dsym(name, binary, **kwargs):
    """Keeps the dSYM of a macOS cc_binary."""
    _dsym_pair(name = name, binary = binary, **dx_language_kwargs(kwargs, compatible_with = limit_by_os("cc_dsym")))

_FEATURES_FLAG = "//command_line_option:features"

def _pdb_transition_impl(settings, _attr):
    features = list(settings[_FEATURES_FLAG])
    if "generate_pdb_file" not in features:
        features.append("generate_pdb_file")
    return {_FEATURES_FLAG: features}

_pdb_transition = transition(
    implementation = _pdb_transition_impl,
    inputs = [_FEATURES_FLAG],
    outputs = [_FEATURES_FLAG],
)

def _pdb_pair_impl(ctx):
    binary = ctx.executable.binary
    target = ctx.attr.binary[0]
    pdbs = getattr(target[OutputGroupInfo], "pdb_file", None)
    if pdbs == None or len(pdbs.to_list()) != 1:
        fail("%s did not produce one pdb_file; the pdb binary must be a Windows cc_binary" % target.label)
    pdb_file = pdbs.to_list()[0]
    manifest = ctx.actions.declare_file(ctx.label.name + ".pdb.json")
    exe = ctx.actions.declare_file(exe_name(ctx.label.name, True))
    ctx.actions.symlink(output = exe, target_file = binary, is_executable = True)
    ctx.actions.run(
        executable = ctx.executable._dx,
        arguments = [
            "symbols_pdb",
            "--in",
            binary.path,
            "--pdb",
            pdb_file.path,
            "--manifest",
            manifest.path,
        ],
        inputs = [binary, pdb_file],
        outputs = [manifest],
        mnemonic = "DxPdb",
        progress_message = "Pairing the PDB of %{label}",
    )
    return [
        DefaultInfo(
            executable = exe,
            files = depset([exe]),
            runfiles = target[DefaultInfo].default_runfiles,
        ),
        OutputGroupInfo(symbols = depset([pdb_file, manifest])),
    ]

_pdb_pair = rule(
    implementation = _pdb_pair_impl,
    doc = "Pairs a Windows cc_binary with the PDB its link wrote; the PDB stays in the symbols group.",
    attrs = {
        "binary": attr.label(
            doc = "The cc_binary whose PDB is kept. Built with the generate_pdb_file feature.",
            executable = True,
            cfg = _pdb_transition,
            mandatory = True,
        ),
        "_dx": attr.label(
            default = Label("@dx_prebuilt//dx:symbols_pdb"),
            executable = True,
            cfg = "exec",
        ),
        "_allowlist_function_transition": attr.label(
            default = Label("@bazel_tools//tools/allowlists/function_transition_allowlist"),
        ),
    },
    executable = True,
)

def pdb(name, binary, **kwargs):
    """Keeps the PDB of a Windows cc_binary."""
    _pdb_pair(name = name, binary = binary, **dx_language_kwargs(kwargs, compatible_with = limit_by_os("cc_pdb")))
