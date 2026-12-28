"""The ocaml_library rule: groups modules and archives them."""

load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load(":cc.bzl", "recorded_libraries")
load(":compile.bzl", "PATH_MAPPED", "TOOLCHAIN_TYPE", "alias_source", "capitalized", "compile_aliases", "work_file")
load(":deps.bzl", "deps_depset", "merge_deps")
load(":providers.bzl", "OCamlArchiveInfo", "OCamlDepsInfo", "OCamlLibraryInfo", "OCamlMemberInfo", "OCamlModuleInfo")

visibility(["//ocaml/private"])

def _library_module(ctx):
    """Compiles the module that gives each module of the manifest its own name; returns None without module_name."""
    if not ctx.attr.module_name:
        return None
    module = capitalized(ctx.attr.module_name)
    members = [
        dep[OCamlMemberInfo] if OCamlMemberInfo in dep else OCamlMemberInfo(library = "", name = dep[OCamlModuleInfo].modname, modname = dep[OCamlModuleInfo].modname)
        for dep in ctx.attr.manifest
        if OCamlMemberInfo in dep or OCamlModuleInfo in dep
    ]
    if module in [member.modname for member in members]:
        fail("%s: remove module_name; the manifest already has the module %s" % (ctx.label, module))
    toolchain = ctx.toolchains[TOOLCHAIN_TYPE]
    native = toolchain.target == "sys"
    struct_file = work_file(ctx, module + (".cmx" if native else ".cmo"))
    object = work_file(ctx, module + toolchain.object_ext) if native else None
    cmi = work_file(ctx, module + ".cmi")
    compile_aliases(ctx, alias_source(ctx, module, ".ml", members), [struct_file] + ([object] if native else []) + [cmi], native = native)
    return struct(
        module = OCamlModuleInfo(modname = module, struct = struct_file, ofile = object),
        sigs = [cmi] + ([struct_file] if native else []),
        objects = [object] if native else [],
    )

def _members(targets, own):
    libraries = [target[OCamlLibraryInfo] for target in targets if OCamlLibraryInfo in target]
    modules = [target[OCamlModuleInfo] for target in targets if OCamlModuleInfo in target] + own
    return struct(
        manifest = depset([module.struct for module in modules], transitive = [library.manifest for library in libraries]),
        ofiles = depset([module.ofile for module in modules if module.ofile], transitive = [library.ofiles for library in libraries]),
    )

def _archive(ctx, members, link_order, cc_info):
    toolchain = ctx.toolchains[TOOLCHAIN_TYPE]
    native = toolchain.target == "sys"
    name = ctx.attr.archive_name or ctx.label.name
    archive = work_file(ctx, name + (".cmxa" if native else ".cma"))
    own = {file: True for file in members.manifest.to_list()}
    args = ctx.actions.args()
    args.add_all(["-a", "-linkall"])
    if native:
        args.add_all(cc_info.linking_context.linker_inputs, map_each = recorded_libraries)
    args.add_all(link_order, map_each = lambda file: file.path if file in own else None, allow_closure = True)
    args.add("-o", archive)
    ctx.actions.run(
        executable = toolchain.compiler,
        arguments = [args],
        inputs = depset(transitive = [members.manifest, members.ofiles]),
        outputs = [archive] + ([work_file(ctx, name + toolchain.archive_ext)] if native and own else []),
        tools = depset(transitive = [toolchain.compiler_files, toolchain.native_files]),
        env = toolchain.cc_link_env_vars,
        mnemonic = "ArchiveOCamlLibrary",
        progress_message = "Archiving OCaml %{output}",
        execution_requirements = {} if native else PATH_MAPPED,
        toolchain = TOOLCHAIN_TYPE,
    )
    return archive

def _ocaml_library_impl(ctx):
    merged = merge_deps(ctx.attr.manifest)
    deps = merged.deps
    library = _library_module(ctx)
    members = _members(ctx.attr.manifest, [library.module] if library else [])
    link_order = deps_depset([library.module.struct] if library else [], deps.cli_link_deps)
    cc_info = cc_common.merge_cc_infos(cc_infos = merged.ccinfos)
    archive = _archive(ctx, members, link_order, cc_info)
    return [
        DefaultInfo(files = depset([archive]), runfiles = ctx.runfiles().merge_all(merged.runfiles)),
        OCamlArchiveInfo(archive = archive),
        OCamlLibraryInfo(manifest = members.manifest, ofiles = members.ofiles),
        OCamlDepsInfo(
            sigs = deps_depset(library.sigs if library else [], deps.sigs),
            cli_link_deps = link_order,
            archives = deps_depset(transitive = deps.archives),
            afiles = deps_depset(transitive = deps.afiles),
            ofiles = deps_depset(library.objects if library else [], deps.ofiles),
            cc_dsos = deps_depset(transitive = deps.cc_dsos),
            dllibs = deps_depset(transitive = deps.dllibs),
        ),
        cc_info,
    ]

ocaml_library = rule(
    implementation = _ocaml_library_impl,
    doc = "Groups OCaml modules and archives them; an executable links the modules, not the archive.",
    attrs = {
        "manifest": attr.label_list(providers = [OCamlDepsInfo], doc = "The modules, signatures and libraries the library groups, in any order."),
        "module_name": attr.string(doc = "The library's module, for a library without a source file of that name: it holds each module of the manifest under its own name."),
        "archive_name": attr.string(doc = "The archive's file name without extension; defaults to the target name."),
    },
    provides = [OCamlArchiveInfo, OCamlLibraryInfo, OCamlDepsInfo, CcInfo],
    toolchains = [TOOLCHAIN_TYPE],
)
