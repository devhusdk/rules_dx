"""The ocaml_module rule: compiles one .ml file, and its .mli file when the interface has no target of its own."""

load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load(":compile.bzl", "COMPILE_ATTRS", "LIBRARY_ATTRS", "TOOLCHAIN_TYPE", "capitalized", "compile_options", "compile_signature", "linked_files", "member_info", "rewritten_source", "run_compiler", "source_scope", "work_file")
load(":deps.bzl", "LINKED_PROVIDERS", "deps_depset", "merge_deps")
load(":providers.bzl", "OCamlDepsInfo", "OCamlMemberInfo", "OCamlModuleInfo", "OCamlSignatureInfo")

visibility(["//ocaml/private"])

def _module_name(ctx, signature, default):
    if not signature:
        return capitalized(ctx.attr.module_name or default)
    if ctx.attr.module_name:
        fail("%s: the signature target %s names the module; remove module_name" % (ctx.label, ctx.attr.sig.label))
    return signature.cmi.basename.removesuffix(".cmi")

def _member(ctx):
    sig = ctx.attr.sig
    if not sig or OCamlSignatureInfo not in sig:
        return member_info(ctx, capitalized(ctx.attr.module_name or ctx.label.name))
    member = sig[OCamlMemberInfo] if OCamlMemberInfo in sig else None
    if (member.library if member else "") != capitalized(ctx.attr.library):
        fail("%s: library must be the same as in the signature target %s" % (ctx.label, sig.label))
    return member

def compile_module(ctx, src, default_name, directory = "", member = None):
    """Compiles the .ml src of a target with MODULE_ATTRS into directory and returns the providers of the module."""
    toolchain = ctx.toolchains[TOOLCHAIN_TYPE]
    native = toolchain.target == "sys"
    sig = ctx.attr.sig
    signature = sig[OCamlSignatureInfo] if sig and OCamlSignatureInfo in sig else None
    name = _module_name(ctx, signature, default_name)
    module = member.modname if member else name
    stem = directory + module
    merged = merge_deps(([sig] if signature else []) + ctx.attr.deps + ctx.attr.open + ctx.attr.cc_deps)
    deps = merged.deps
    scope = source_scope(ctx, module + "__siblings", member, deps.sigs)
    interface_aliases = signature.aliases if signature else []
    if sig and not signature:
        signature = compile_signature(ctx, stem, ctx.file.sig, scope)

    options = compile_options(toolchain.module_compile_opts + toolchain.compile_opts, ctx.attr.opts) + scope.opts
    struct_file = work_file(ctx, stem + (".cmx" if native else ".cmo"))
    object = work_file(ctx, stem + toolchain.object_ext) if native else None
    cmi = signature.cmi if signature else work_file(ctx, stem + ".cmi")
    cmt = work_file(ctx, stem + ".cmt") if "-bin-annot" in options else None
    run_compiler(
        ctx,
        "CompileOCamlModule",
        rewritten_source(ctx, stem, src),
        options,
        scope.sigs,
        [struct_file] + [file for file in [object, None if signature else cmi, cmt] if file],
        cmi = signature.cmi if signature else None,
        native = native,
        opens = scope.opens,
        original = src,
    )
    compiled = OCamlModuleInfo(modname = module, struct = struct_file, ofile = object, aliases = scope.aliases + interface_aliases)
    linked = linked_files(scope.aliases + [compiled])
    inlinable = signature.xmo if signature else "-opaque" not in options
    cmti = signature.cmti if signature else None
    return struct(
        runfiles = ctx.runfiles(ctx.files.data).merge_all(merged.runfiles + [dep[DefaultInfo].default_runfiles for dep in ctx.attr.data]),
        module = compiled,
        deps = OCamlDepsInfo(
            sigs = deps_depset([cmi] + scope.own + ([struct_file] if native and inlinable else []), deps.sigs),
            cli_link_deps = deps_depset(linked.structs, deps.cli_link_deps),
            archives = deps_depset(transitive = deps.archives),
            afiles = deps_depset(transitive = deps.afiles),
            ofiles = deps_depset(linked.ofiles, deps.ofiles),
            cc_dsos = deps_depset(transitive = deps.cc_dsos),
            dllibs = deps_depset(transitive = deps.dllibs),
        ),
        cc = cc_common.merge_cc_infos(cc_infos = merged.ccinfos),
        groups = OutputGroupInfo(
            cmt = depset([cmt] if cmt else []),
            cmti = depset([cmti] if cmti else []),
            ofiles = depset([object] if object else []),
            ppx_rewritten = depset([file for file in [cmt, cmti] if file and ctx.attr.ppx]),
        ),
    )

def _ocaml_module_impl(ctx):
    member = _member(ctx)
    compiled = compile_module(ctx, ctx.file.src, ctx.label.name, member = member)
    return [
        DefaultInfo(files = depset([compiled.module.struct]), runfiles = compiled.runfiles),
        compiled.module,
        compiled.deps,
        compiled.cc,
        compiled.groups,
    ] + ([member] if member else [])

MODULE_ATTRS = COMPILE_ATTRS | {
    "sig": attr.label(allow_single_file = [".cmi", ".mli"], doc = "The .mli file, or the ocaml_signature target that compiles it."),
    "deps": attr.label_list(providers = LINKED_PROVIDERS, doc = "The OCaml targets the source names, and C libraries it links."),
    "data": attr.label_list(allow_files = True, doc = "Files the source reads at run time."),
    "cc_deps": attr.label_list(providers = [CcInfo], doc = "The C libraries the source's externals need."),
}

ocaml_module = rule(
    implementation = _ocaml_module_impl,
    doc = "Compiles one OCaml module.",
    attrs = MODULE_ATTRS | LIBRARY_ATTRS | {
        "src": attr.label(allow_single_file = [".ml"], mandatory = True, doc = "The .ml file."),
    },
    provides = [OCamlModuleInfo, OCamlDepsInfo, CcInfo],
    toolchains = [TOOLCHAIN_TYPE],
)
