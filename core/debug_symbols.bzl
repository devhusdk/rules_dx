"""The <name>.debug_symbols target of a native binary."""

load("@rules_cc//cc:find_cc_toolchain.bzl", "CC_TOOLCHAIN_TYPE")
load(":native_coverage.bzl", "dx_native_coverage_toolchains", "dx_optional_cc_toolchain", "dx_toolchain_tool")
load(":outputs.bzl", "dx_output_tags", "dx_pick_kwargs")
load(":platform.bzl", "PLATFORMS_ATTRS", "moved_platform_transition")
load(":platform_key.bzl", "on_os", "only_on")
load(":wrapper.bzl", "dx_platform_kwargs")

visibility(["//cc/private", "//cuda/private", "//fortran/private", "//rust/private"])

_DSYM_FLAG = "//command_line_option:apple_generate_dsym"
_FEATURES_FLAG = "//command_line_option:features"
_PDB_FEATURE = "generate_pdb_file"

def _binary_transition_impl(settings, attr):
    features = list(settings[_FEATURES_FLAG])
    if attr.form == "pdb" and _PDB_FEATURE not in features:
        features.append(_PDB_FEATURE)
    return {
        _DSYM_FLAG: attr.form == "dsym" or settings[_DSYM_FLAG],
        _FEATURES_FLAG: features,
    }

_binary_transition = transition(
    implementation = _binary_transition_impl,
    inputs = [_DSYM_FLAG, _FEATURES_FLAG],
    outputs = [_DSYM_FLAG, _FEATURES_FLAG],
)

def _linked_symbols(ctx, groups, what):
    """Returns the one symbols file that the link of the binary wrote into any of the output groups."""
    target = ctx.attr.binary[0]
    for group in groups:
        files = getattr(target[OutputGroupInfo], group, depset()).to_list() if OutputGroupInfo in target else []
        if len(files) == 1:
            return files[0]
    fail("{}: the link of {} wrote no {}; build the binary with debug info".format(ctx.label, target.label, what))

def _split(ctx, binary, declare):
    from_toolchain = dx_toolchain_tool(dx_optional_cc_toolchain(ctx), "llvm-objcopy")
    objcopy = from_toolchain or ctx.executable._llvm_objcopy
    stripped = declare("")
    debug = declare(".debug")
    manifest = declare(".symbols.json")
    ctx.actions.run(
        executable = ctx.executable._split,
        arguments = [
            "symbols_split",
            "--objcopy",
            objcopy.path,
            "--in",
            binary.path,
            "--stripped",
            stripped.path,
            "--debug",
            debug.path,
            "--manifest",
            manifest.path,
        ],
        inputs = [binary],
        tools = [objcopy],
        outputs = [stripped, debug, manifest],
        mnemonic = "DxSplitDebugInfo",
        toolchain = CC_TOOLCHAIN_TYPE if from_toolchain else None,
        progress_message = "Splitting debug info of %{label}",
    )
    return stripped, [debug, manifest]

def _dsym(ctx, binary, declare):
    bundle = _linked_symbols(ctx, ["dsyms", "dsym_folder"], "dSYM")
    dsymutil = ctx.executable._dsymutil
    manifest = declare(".dsym.json")
    ctx.actions.run(
        executable = ctx.executable._dsym,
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
    return _link_binary(ctx, binary, declare), [bundle, manifest]

def _pdb(ctx, binary, declare):
    pdb = _linked_symbols(ctx, ["pdb_file"], "PDB")
    manifest = declare(".pdb.json")
    ctx.actions.run(
        executable = ctx.executable._pdb,
        arguments = [
            "symbols_pdb",
            "--in",
            binary.path,
            "--pdb",
            pdb.path,
            "--manifest",
            manifest.path,
        ],
        inputs = [binary, pdb],
        outputs = [manifest],
        mnemonic = "DxPdb",
        progress_message = "Pairing the PDB of %{label}",
    )
    return _link_binary(ctx, binary, declare), [pdb, manifest]

def _link_binary(ctx, binary, declare):
    linked = declare("")
    ctx.actions.symlink(output = linked, target_file = binary, is_executable = True)
    return linked

_FORMS = {
    "dsym": _dsym,
    "pdb": _pdb,
    "split": _split,
}

def _debug_symbols_impl(ctx):
    binary = ctx.executable.binary

    def _declare(suffix):
        return ctx.actions.declare_file(ctx.label.name + "/" + binary.basename + suffix)

    shipped, symbols = _FORMS[ctx.attr.form](ctx, binary, _declare)
    return [
        DefaultInfo(files = depset([shipped] + symbols)),
        OutputGroupInfo(binary = depset([shipped]), symbols = depset(symbols)),
    ]

_debug_symbols = rule(
    implementation = _debug_symbols_impl,
    doc = "Writes a native binary as it ships, its debug symbols and a manifest that ties the two together.",
    attrs = PLATFORMS_ATTRS | {
        "binary": attr.label(
            doc = "The binary whose debug symbols are kept.",
            executable = True,
            cfg = _binary_transition,
            mandatory = True,
        ),
        "form": attr.string(
            doc = "How the target platform keeps debug symbols, set by the macro.",
            mandatory = True,
        ),
        "_allowlist_function_transition": attr.label(
            default = Label("@bazel_tools//tools/allowlists/function_transition_allowlist"),
        ),
        "_dsym": attr.label(
            default = Label("@dx_prebuilt//dx:symbols_dsym"),
            executable = True,
            cfg = "exec",
        ),
        "_dsymutil": attr.label(
            default = Label("@llvm//tools:dsymutil"),
            allow_single_file = True,
            executable = True,
            cfg = "exec",
        ),
        "_llvm_objcopy": attr.label(
            default = Label("@llvm//tools:llvm-objcopy"),
            executable = True,
            allow_files = True,
            cfg = "exec",
        ),
        "_pdb": attr.label(
            default = Label("@dx_prebuilt//dx:symbols_pdb"),
            executable = True,
            cfg = "exec",
        ),
        "_split": attr.label(
            default = Label("@dx_prebuilt//dx:symbols_split"),
            executable = True,
            cfg = "exec",
        ),
    },
    cfg = moved_platform_transition(),
    toolchains = dx_native_coverage_toolchains(),
    fragments = ["cpp"],
)

# Why: debug symbol targets know only the ELF, Mach-O and PDB forms of these three systems.
_SYSTEMS = [Label("@platforms//os:" + system) for system in ["linux", "macos", "windows"]]

def dx_debug_symbols(name, kwargs, visibility = None):
    """Declares <name>.debug_symbols for the native binary name, from the kwargs its user gave. Only a build that names it does the work, and the tag no-debug_symbols turns it off."""
    tags = dx_output_tags("debug_symbols", kwargs.get("tags"))
    if tags == None:
        return
    platform = dx_platform_kwargs(kwargs)
    _debug_symbols(
        name = name + ".debug_symbols",
        binary = ":" + name,
        form = on_os("", linux = "split", macos = "dsym", windows = "pdb"),
        tags = tags,
        visibility = visibility,
        **(dx_pick_kwargs(kwargs, ("testonly",)) | platform | {"target_compatible_with": (platform.get("target_compatible_with") or []) + only_on(_SYSTEMS)}),
    )
