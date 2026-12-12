"""Cap'n Proto C++, Rust and Java code generation from the pinned source archives."""

load("@rules_cc//cc:find_cc_toolchain.bzl", "CC_TOOLCHAIN_ATTRS", "find_cpp_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_java//java/common:java_common.bzl", "java_common")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("@rules_rust//rust:defs.bzl", "rust_library")
load("//core:resources.bzl", "dx_tiny_resources")
load("//core:stage.bzl", "check_import_paths")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/codegen:codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_library_providers", "codegen_package_file", "codegen_rust_library_kwargs", "codegen_srcjar", "codegen_tree_file")
load("//core/private/testing:providers.bzl", "display_label")
load(":providers.bzl", "CapnprotoInfo")

_PRIVATE_ATTRS = {
    "_capnp": attr.label(
        default = Label("@dx_prebuilt//:capnp"),
        executable = True,
        cfg = "exec",
    ),
    "_capnpc_cxx": attr.label(
        default = Label("@dx_capnproto//src/capnp:capnpc-c++"),
        executable = True,
        cfg = "exec",
    ),
    "_capnpc_java": attr.label(
        default = Label("@dx_capnproto_java//:capnpc-java"),
        executable = True,
        cfg = "exec",
    ),
    "_capnpc_rust_dx": attr.label(
        default = Label("@dx_prebuilt//dx:capnpc_rust_dx"),
        executable = True,
        cfg = "exec",
    ),
}

CapnpCcAspectInfo = provider(
    doc = "C++ generated and compiled for one capnproto_library closure.",
    fields = {
        "cc_info": "CcInfo of the generated code of the closure.",
        "generated": "List[File]: headers and sources generated for this library's own schemas.",
    },
)

def _cc_aspect_impl(target, ctx):
    info = target[CapnprotoInfo]
    name = target.label.name
    pkg = target.label.package
    out_subdir = "_capnp_cc"
    out_root = ctx.bin_dir.path + "/" + (pkg + "/" if pkg else "") + out_subdir
    headers = []
    sources = []
    args = ctx.actions.args()
    args.add("compile")
    args.add("--no-standard-import")
    args.add_all(info.stage_roots, before_each = "-I")
    args.add("--src-prefix", info.stage_root)
    args.add_all(["-o" + ctx.executable._capnpc_cxx.path + ":" + out_root])
    for src in info.direct_srcs:
        header = ctx.actions.declare_file(out_subdir + "/" + src.short_path + ".h")
        source = ctx.actions.declare_file(out_subdir + "/" + src.short_path + ".c++")
        headers.append(header)
        sources.append(source)
    args.add_all(info.direct_staged)
    if sources:
        ctx.actions.run(
            executable = ctx.executable._capnp,
            toolchain = None,
            tools = [ctx.executable._capnpc_cxx],
            inputs = info.staged,
            outputs = headers + sources,
            arguments = [args],
            mnemonic = "CapnpCpp",
            progress_message = "capnp compile --c++ " + str(target.label),
        )
    runtime = ctx.attr._runtime[CcInfo]
    dep_infos = [dep[CapnpCcAspectInfo].cc_info for dep in ctx.rule.attr.deps]
    own_context = cc_common.create_compilation_context(
        headers = depset(headers),
        quote_includes = depset([out_root]),
        includes = depset([out_root]),
    )
    cc_toolchain = find_cpp_toolchain(ctx)
    feature_configuration = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc_toolchain,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    own_infos = []
    if sources:
        compilation_context, outputs = cc_common.compile(
            name = name + "_capnp_cc",
            actions = ctx.actions,
            feature_configuration = feature_configuration,
            cc_toolchain = cc_toolchain,
            srcs = sources,
            public_hdrs = headers,
            quote_includes = [out_root],
            includes = [out_root],
            compilation_contexts = [runtime.compilation_context] + [d.compilation_context for d in dep_infos],
            user_compile_flags = ["-std=c++17"],
        )
        linking_context, _ = cc_common.create_linking_context_from_compilation_outputs(
            name = name + "_capnp_cc",
            disallow_dynamic_library = True,
            actions = ctx.actions,
            feature_configuration = feature_configuration,
            cc_toolchain = cc_toolchain,
            compilation_outputs = outputs,
            linking_contexts = [runtime.linking_context] + [d.linking_context for d in dep_infos],
        )
        own_infos.append(CcInfo(compilation_context = compilation_context, linking_context = linking_context))
    else:
        own_infos.append(CcInfo(compilation_context = own_context))
    return [CapnpCcAspectInfo(
        cc_info = cc_common.merge_cc_infos(cc_infos = own_infos + dep_infos),
        generated = headers + sources,
    )]

_cc_aspect = aspect(
    implementation = _cc_aspect_impl,
    attr_aspects = ["deps"],
    attrs = dict(
        _PRIVATE_ATTRS,
        _runtime = attr.label(default = Label("@dx_capnproto//src/capnp:capnp_runtime"), providers = [CcInfo]),
    ) | CC_TOOLCHAIN_ATTRS,
    required_providers = [CapnprotoInfo],
    provides = [CapnpCcAspectInfo],
    fragments = ["cpp"],
    toolchains = use_cc_toolchain(),
)

def _check_deps(ctx):
    check_import_paths("capnp", ctx.label, depset(transitive = [dep[CapnprotoInfo].transitive_imports for dep in ctx.attr.deps]).to_list())

def _cc_library_impl(ctx):
    _check_deps(ctx)
    aspect_infos = [dep[CapnpCcAspectInfo] for dep in ctx.attr.deps]
    own = [f for info in aspect_infos for f in info.generated]
    cc_info = cc_common.merge_cc_infos(
        cc_infos = [ctx.attr._runtime[CcInfo]] + [info.cc_info for info in aspect_infos],
    )
    return [
        DefaultInfo(files = depset(own)),
        cc_info,
        dx_quality_sources([], [], str(ctx.label)),
    ] + codegen_library_providers(ctx, "capnp", "cpp", [codegen_tree_file(f) for f in own])

capnproto_cc_library = rule(
    implementation = _cc_library_impl,
    doc = "C++ code and runtime for capnproto_library schemas. Each library is generated and compiled once, by its own aspect.",
    attrs = {
        "deps": attr.label_list(
            providers = [CapnprotoInfo],
            aspects = [_cc_aspect],
            doc = "capnproto_library targets to generate C++ for.",
        ),
        "_runtime": attr.label(default = Label("@dx_capnproto//src/capnp:capnp_runtime"), providers = [CcInfo]),
    } | CODEGEN_LIBRARY_ATTRS,
    provides = [CcInfo],
)

CapnpJavaAspectInfo = provider(
    doc = "Java sources and classes generated for one capnproto_library closure.",
    fields = {
        "java_info": "JavaInfo of the compiled generated sources of the closure.",
        "srcjar": "File or None: srcjar of this library's own schemas.",
    },
)

_JAVA_TOOLCHAIN = "@bazel_tools//tools/jdk:toolchain_type"

def _java_aspect_impl(target, ctx):
    info = target[CapnprotoInfo]
    name = target.label.name
    dep_infos = [dep[CapnpJavaAspectInfo].java_info for dep in ctx.rule.attr.deps]
    runtime = ctx.attr._runtime[JavaInfo]
    if not info.direct_srcs:
        return [CapnpJavaAspectInfo(java_info = java_common.merge(dep_infos + [runtime]), srcjar = None)]
    tree = ctx.actions.declare_directory("_capnp_java/" + name + "_src")
    args = ctx.actions.args()
    args.add("compile")
    args.add("--no-standard-import")
    args.add_all(info.stage_roots, before_each = "-I")
    args.add("--src-prefix", info.stage_root)
    args.add("-o" + ctx.executable._capnpc_java.path + ":" + tree.path)
    args.add_all(info.direct_staged)
    ctx.actions.run(
        executable = ctx.executable._capnp,
        toolchain = None,
        tools = [ctx.executable._capnpc_java],
        inputs = info.staged,
        outputs = [tree],
        arguments = [args],
        mnemonic = "CapnpJava",
        progress_message = "capnp compile --java " + str(target.label),
    )
    srcjar = codegen_srcjar(ctx, tree, "_capnp_java/" + name + ".srcjar", "CapnpJavaSrcjar")
    jar = ctx.actions.declare_file("_capnp_java/" + name + ".jar")
    java_info = java_common.compile(
        ctx,
        source_jars = [srcjar],
        deps = dep_infos + [runtime],
        output = jar,
        java_toolchain = ctx.toolchains[_JAVA_TOOLCHAIN].java,
        javac_opts = ["-Xlint:none", "-nowarn"],
    )
    return [CapnpJavaAspectInfo(java_info = java_info, srcjar = srcjar)]

_java_aspect = aspect(
    implementation = _java_aspect_impl,
    attr_aspects = ["deps"],
    attrs = dict(_PRIVATE_ATTRS, **{
        "_runtime": attr.label(default = Label("//capnproto:runtime_java"), providers = [JavaInfo]),
        "_zipper": attr.label(default = Label("@bazel_tools//tools/zip:zipper"), executable = True, cfg = "exec"),
    }),
    required_providers = [CapnprotoInfo],
    provides = [CapnpJavaAspectInfo],
    toolchains = [_JAVA_TOOLCHAIN],
    fragments = ["java"],
)

def _java_library_impl(ctx):
    _check_deps(ctx)
    aspect_infos = [dep[CapnpJavaAspectInfo] for dep in ctx.attr.deps]
    srcjars = [info.srcjar for info in aspect_infos if info.srcjar]
    java_info = java_common.merge([info.java_info for info in aspect_infos] + [ctx.attr._runtime[JavaInfo]])
    return [
        DefaultInfo(files = depset(srcjars)),
        java_info,
        dx_quality_sources([], [], str(ctx.label)),
    ] + codegen_library_providers(ctx, "capnp", "java", [codegen_package_file(f) for f in srcjars])

capnproto_java_library = rule(
    implementation = _java_library_impl,
    doc = "Java classes and runtime for capnproto_library schemas. Each library is generated and compiled once, by its own aspect. Every schema needs the $Java.package annotation from /capnp/java.capnp.",
    attrs = {
        "deps": attr.label_list(
            providers = [CapnprotoInfo],
            aspects = [_java_aspect],
            doc = "capnproto_library targets to generate Java for.",
        ),
        "_runtime": attr.label(default = Label("//capnproto:runtime_java"), providers = [JavaInfo]),
    } | CODEGEN_LIBRARY_ATTRS,
    provides = [JavaInfo],
)

CapnpRustCrateInfo = provider(
    doc = "The Rust crate generated for one capnproto_library.",
    fields = {
        "crate_name": "string: the crate name dependents import.",
        "library": "string: label of the capnproto_library the crate was generated from.",
        "schemas": "List[string]: import paths of the schemas the crate owns.",
    },
)

def _module_name(path):
    stem = path.rpartition("/")[2]
    if not stem.endswith(".capnp") or len(stem) == len(".capnp"):
        fail("capnproto_rust_library: " + path + " is not a .capnp schema")
    return stem[:-len(".capnp")].replace("-", "_") + "_capnp"

def _rust_srcs_impl(ctx):
    info = ctx.attr.library[CapnprotoInfo]
    crates = {dep[CapnpRustCrateInfo].library: dep[CapnpRustCrateInfo] for dep in ctx.attr.crate_deps}
    for direct in info.direct_deps:
        if direct.label not in crates:
            fail(
                "capnproto_rust_library " + display_label(ctx.label) + ": " + display_label(ctx.attr.library.label) +
                " depends on " + direct.label + ", which has no capnproto_rust_library in deps. Rust sees only " +
                "direct dependencies, so add a capnproto_rust_library of " + direct.label + " to deps",
            )
    if not info.direct_srcs:
        fail("capnproto_rust_library " + display_label(ctx.label) + ": " + display_label(ctx.attr.library.label) + " owns no schemas")
    modules = {}
    for src in info.direct_srcs:
        module = _module_name(src.short_path)
        if module in modules.values():
            fail(
                "capnproto_rust_library " + display_label(ctx.label) + ": two schemas of " + display_label(ctx.attr.library.label) +
                " generate module " + module + "; rename one or split the library",
            )
        modules[src.short_path] = module
    out_subdir = ctx.label.name + "_capnp_rs"
    generated = []
    for src in info.direct_srcs:
        dirname = src.short_path.rpartition("/")[0]
        generated.append(ctx.actions.declare_file(out_subdir + "/" + (dirname + "/" if dirname else "") + modules[src.short_path] + ".rs"))
    lib = ctx.actions.declare_file(out_subdir + "/lib.rs")
    check_import_paths("capnp", ctx.label, info.transitive_imports.to_list())
    pkg = ctx.label.package
    out_dir = ctx.bin_dir.path + "/" + (pkg + "/" if pkg else "") + out_subdir
    args = ctx.actions.args()
    args.add("capnpc_rust_dx")
    args.add("--capnp", ctx.executable._capnp)
    args.add("--root", info.stage_root)
    args.add_all(info.stage_roots, before_each = "--import-path")
    args.add("--out", out_dir)
    for src in info.direct_srcs:
        args.add("--own", src.short_path)
    for dep in crates.values():
        for path in dep.schemas:
            args.add("--provide", path + "=" + dep.crate_name)
    ctx.actions.run(
        executable = ctx.executable._capnpc_rust_dx,
        toolchain = None,
        tools = [ctx.executable._capnp],
        inputs = info.staged,
        outputs = generated + [lib],
        arguments = [args],
        mnemonic = "CapnpRust",
        resource_set = dx_tiny_resources,
        progress_message = "capnp compile --rust " + display_label(ctx.attr.library.label),
    )
    return [
        DefaultInfo(files = depset([lib] + generated)),
        dx_quality_sources([], [], str(ctx.label)),
        CapnpRustCrateInfo(
            crate_name = ctx.attr.crate_name,
            library = info.label,
            schemas = [src.short_path for src in info.direct_srcs],
        ),
    ] + codegen_library_providers(ctx, "capnp", "rust", [codegen_tree_file(f) for f in generated])

_capnp_rust_srcs = rule(
    implementation = _rust_srcs_impl,
    doc = "Runs capnp and capnpc over one capnproto_library and writes its crate sources.",
    attrs = {
        "crate_deps": attr.label_list(
            providers = [CapnpRustCrateInfo],
            doc = "NAME_generated targets of the capnproto_rust_library of every direct capnp dep.",
        ),
        "crate_name": attr.string(mandatory = True),
        "library": attr.label(
            providers = [CapnprotoInfo],
            mandatory = True,
            doc = "capnproto_library whose schemas the crate owns.",
        ),
    } | _PRIVATE_ATTRS | CODEGEN_LIBRARY_ATTRS,
)

def capnproto_rust_library(name, library, crate_name = None, deps = None, codegen_path = None, **kwargs):
    """Rust crate for one capnproto_library."""
    deps = deps or []
    generated = name + "_generated"
    crate = (crate_name or name).replace("-", "_")
    _capnp_rust_srcs(
        name = generated,
        library = library,
        crate_name = crate,
        crate_deps = [str(native.package_relative_label(dep)) + "_generated" for dep in deps],
        codegen_path = codegen_path,
        tags = kwargs.get("tags"),
        testonly = kwargs.get("testonly"),
        visibility = kwargs.get("visibility"),
    )
    rust_library(**codegen_rust_library_kwargs(name, ":" + generated, crate, [Label("//capnproto:runtime_rust")], deps, kwargs))
