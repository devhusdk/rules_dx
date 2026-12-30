"""Rules over the resolved Julia toolchain for the source-built runtime."""

load("@dx_prebuilt//:downloads.bzl", "DOWNLOADED")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//cli/prebuilt:tools.bzl", "TOOLS", "release_parts")
load("//core:platform_key.bzl", "only_on", "platform_constraints")
load("//core:rlocation.bzl", "rlocation_path")
load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE", "coreutils_copy", "coreutils_copy_tree")
load("//core/modules:platforms.bzl", "EMULATED_BY")
load("//core/modules:versions.bzl", "JULIA_RUNTIME_VERSION")

visibility("public")

_JULIA_TOOLCHAIN = str(Label("//julia:toolchain_type"))
_VERSION_SETTING = str(Label("//julia/private/runtime:version"))
_STOCK_SETTING = str(Label("//julia/private/settings:stock"))

_COPIED_TREES = [
    "share/julia/Compiler",
    "share/julia/base",
    "share/julia/stdlib",
    "share/julia/terminfo",
]

_TRIPLETS = {
    "linux_arm64": "aarch64_linux_gnu",
    "linux_x86_64": "x86_64_linux_gnu",
    "macos_arm64": "aarch64_apple_darwin",
    "windows_x86_64": "x86_64_w64_mingw32",
}

_STOCK_TRIPLETS = _TRIPLETS | {platform: _TRIPLETS[emulated] for platform, emulated in EMULATED_BY.items()}

def _prebuilt_libraries(platform):
    suffix = "_windows" if platform.startswith("windows_") else ""
    return [name + suffix for name in ["julia_codegen", "julia_internal"]]

SOURCE_PLATFORMS = [
    platform
    for platform in _STOCK_TRIPLETS
    if all([EMULATED_BY.get(platform, platform) in TOOLS[name].platforms for name in _prebuilt_libraries(platform)])
]

SOURCE_COMPATIBLE_WITH = only_on([Label("//core/platforms:" + platform) for platform in SOURCE_PLATFORMS])

def source_exec_compatible_with(platform, downloaded, source_constraints):
    """Returns the exec constraints of a platform's source toolchain: none when downloaded, the DOWNLOADED of @dx_prebuilt, has both libraries for it, else source_constraints."""
    key = "_".join(release_parts(platform))
    if all([key in downloaded.get(name, []) for name in _prebuilt_libraries(platform)]):
        return []
    return source_constraints

# Why: a platform without prebuilt libraries builds them from source, which needs a Linux exec host.
SOURCE_EXEC_COMPATIBLE_WITH = {
    platform: source_exec_compatible_with(platform, DOWNLOADED, ["@platforms//os:linux"])
    for platform in SOURCE_PLATFORMS
}

def julia_source_toolchain_targets(name, toolchain = Label("//julia/private/runtime:source_julia"), toolchain_type = Label(_JULIA_TOOLCHAIN)):
    """Declares the toolchain <name>_<platform> that runs every Julia action and binary of each source platform on the source-built libjulia-internal and libjulia-codegen."""
    for platform in SOURCE_PLATFORMS:
        native.toolchain(
            name = name + "_" + platform,
            exec_compatible_with = SOURCE_EXEC_COMPATIBLE_WITH[platform],
            target_compatible_with = platform_constraints(platform),
            target_settings = [
                Label("//config:toolchains_on"),
                Label("//julia/private/runtime:source_runtime"),
                Label("//julia/private/runtime:runtime_version"),
            ],
            toolchain = toolchain,
            toolchain_type = toolchain_type,
        )

def julia_stock_toolchain_targets(name, toolchain = None, toolchain_type = Label(_JULIA_TOOLCHAIN)):
    """Declares the toolchain <name>_<version>_<platform> for the Julia release of each platform in @julia_toolchains.

    With the dx toolchains on, a source platform only runs the source-built libraries, so there the
    release serves nothing but the build of that toolchain. A build that cannot have the source
    toolchain fails instead of running the release.
    """
    for platform, triplet in _STOCK_TRIPLETS.items():
        release = Label("@julia_toolchains//:julia_{}_{}_toolchain".format(JULIA_RUNTIME_VERSION, triplet))
        native.toolchain(
            name = "{}_{}_{}".format(name, JULIA_RUNTIME_VERSION, platform),
            target_compatible_with = platform_constraints(platform),
            target_settings = [Label("//julia/private/runtime:runtime_version")] + ([Label("//julia/private/runtime:stock_runtime")] if platform in SOURCE_PLATFORMS else []),
            toolchain = toolchain or release,
            toolchain_type = toolchain_type,
        )

def _runtime_version_impl(_settings, _attr):
    return {_STOCK_SETTING: True, _VERSION_SETTING: JULIA_RUNTIME_VERSION}

_runtime_version = transition(
    implementation = _runtime_version_impl,
    inputs = [],
    outputs = [_STOCK_SETTING, _VERSION_SETTING],
)

def _julia_runtime_files_impl(ctx):
    toolchain = ctx.toolchains[_JULIA_TOOLCHAIN]
    return [DefaultInfo(
        files = depset([toolchain.julia]),
        runfiles = ctx.runfiles(files = [toolchain.julia], transitive_files = toolchain.all_files),
    )]

julia_runtime_files = rule(
    implementation = _julia_runtime_files_impl,
    doc = "The julia executable of the runtime's Julia toolchain, with every file of its tree in runfiles.",
    cfg = _runtime_version,
    toolchains = [_JULIA_TOOLCHAIN],
)

def _julia_shipped_libs_impl(ctx):
    wanted = {name: None for name in ctx.attr.libraries}
    found = {}
    for f in ctx.toolchains[_JULIA_TOOLCHAIN].all_files.to_list():
        if f.basename in wanted and f.basename not in found:
            found[f.basename] = f
    missing = [name for name in ctx.attr.libraries if name not in found]
    if missing:
        fail("the Julia toolchain ships no {}".format(", ".join(missing)))
    libraries = [found[name] for name in ctx.attr.libraries]
    paths = [f.path for f in libraries]
    linker_input = cc_common.create_linker_input(
        owner = ctx.label,
        user_link_flags = paths if libraries[0].extension == "dll" else ["-Wl,--push-state,--no-as-needed"] + paths + ["-Wl,--pop-state"],
        additional_inputs = depset(libraries),
    )
    return [CcInfo(linking_context = cc_common.create_linking_context(
        linker_inputs = depset([linker_input]),
    ))]

julia_shipped_libs = rule(
    implementation = _julia_shipped_libs_impl,
    doc = "Links against shared libraries of the runtime's Julia toolchain, found by file name, by path rather than as dynamic libraries, so the link adds no runpath into this build's output tree, and needs each of them whether used or not.",
    cfg = _runtime_version,
    attrs = {
        "libraries": attr.string_list(doc = "File names of the shared libraries.", mandatory = True),
    },
    toolchains = [_JULIA_TOOLCHAIN],
)

def _julia_source_toolchain_impl(ctx):
    stock = ctx.toolchains[_JULIA_TOOLCHAIN]
    root = stock.julia.dirname.rpartition("/")[0] + "/"
    directory = "{}/{}/".format(ctx.label.name, stock.julia.dirname.split("/")[-2])
    built = {}
    aliases = {}
    windows = stock.julia.extension == "exe"
    for stem, target in ctx.attr.libraries.items():
        name = stem + (".dll" if windows else ".so." + JULIA_RUNTIME_VERSION)
        files = target[DefaultInfo].files.to_list()
        found = [f for f in files if f.basename == name] or files
        if len(found) != 1:
            fail("{} holds no {} and is not one file".format(target.label, name))
        library = ("bin/" if windows else "lib/julia/") + name
        built[library] = found[0]
        if windows:
            continue
        aliases["lib/julia/{}.so".format(stem)] = library
        aliases[library.rpartition(".")[0]] = library
    tree = {}
    links = []
    for f in stock.all_files.to_list():
        if not f.path.startswith(root):
            fail("{} lies outside the Julia tree {}".format(f.path, root))
        rel = f.path[len(root):]
        if rel in tree:
            continue
        if rel in _COPIED_TREES:
            tree[rel] = ctx.actions.declare_directory(directory + rel)
            coreutils_copy_tree(ctx, f.path, [f], tree[rel], "JuliaRuntimeCopy")
            continue
        out = ctx.actions.declare_file(directory + rel)
        tree[rel] = out

        if rel in built:
            coreutils_copy(ctx, built[rel], out, "JuliaRuntimeCopy")
        elif rel.startswith("bin/") or rel.startswith("lib/libjulia.so"):
            coreutils_copy(ctx, f, out, "JuliaRuntimeCopy")
        elif rel in aliases:
            links.append(rel)
        else:
            ctx.actions.symlink(output = out, target_file = f)
    for library in built:
        if library not in tree:
            fail("the Julia toolchain ships no " + library)
    for rel in links:
        ctx.actions.symlink(output = tree[rel], target_file = tree[aliases[rel]])

    julia = tree[stock.julia.path[len(root):]]
    make_variable_info = platform_common.TemplateVariableInfo({
        "JULIA": julia.path,
        "JULIA_CPU_TARGET": stock.cpu_target,
        "JULIA_RLOCATIONPATH": rlocation_path(ctx, julia),
    })
    fields = {
        name: getattr(stock, name)
        for name in dir(stock)
        if type(getattr(stock, name)) != "builtin_function_or_method"
    }
    fields.update(
        all_files = depset(tree.values()),
        julia = julia,
        link_files = depset([tree[f.path[len(root):]] for f in stock.link_files.to_list()]),
        make_variable_info = make_variable_info,
        sysimage = tree[stock.sysimage.path[len(root):]] if stock.sysimage else None,
    )
    return [
        platform_common.ToolchainInfo(**fields),
        make_variable_info,
    ]

julia_source_toolchain = rule(
    implementation = _julia_source_toolchain_impl,
    doc = "The runtime's Julia toolchain with the source-built libjulia-internal and libjulia-codegen in its tree.",
    cfg = _runtime_version,
    attrs = {
        "libraries": attr.string_keyed_label_dict(doc = "Library name without its suffix, such as libjulia-internal, to the source build, its release prebuilt or the guard stub.", mandatory = True, allow_files = True),
    },
    toolchains = [_JULIA_TOOLCHAIN, COREUTILS_TOOLCHAIN_TYPE],
)
