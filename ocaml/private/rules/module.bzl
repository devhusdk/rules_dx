"""The ocaml_module rule: compiles one .ml file, and its .mli file when the interface has no target of its own."""

load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_cc//cc/common:cc_shared_library_info.bzl", "CcSharedLibraryInfo")
load(":compile.bzl", "COMPILE_ATTRS", "TOOLCHAIN_TYPE", "capitalized", "compile_options", "compile_signature", "rewritten_source", "run_compiler", "work_file")
load(":deps.bzl", "deps_depset", "merge_deps")
load(":providers.bzl", "OCamlDepsInfo", "OCamlModuleInfo", "OCamlSignatureInfo")

visibility(["//ocaml/private", "//ocaml/tests/fixtures/negative"])

def _module_name(ctx, signature):
    if not signature:
        return capitalized(ctx.attr.module_name or ctx.label.name)
    if ctx.attr.module_name:
        fail("%s: the signature target %s names the module; remove module_name" % (ctx.label, ctx.attr.sig.label))
    return signature.cmi.basename.removesuffix(".cmi")

def _ocaml_module_impl(ctx):
    toolchain = ctx.toolchains[TOOLCHAIN_TYPE]
    native = toolchain.target == "sys"
    sig = ctx.attr.sig
    signature = sig[OCamlSignatureInfo] if sig and OCamlSignatureInfo in sig else None
    module = _module_name(ctx, signature)
    merged = merge_deps(([sig] if signature else []) + ctx.attr.deps + ctx.attr.open + ctx.attr.cc_deps)
    deps = merged.deps
    sigs = deps_depset(transitive = deps.sigs)
    if sig and not signature:
        signature = compile_signature(ctx, module, ctx.file.sig, sigs)

    options = compile_options(toolchain.module_compile_opts + toolchain.compile_opts, ctx.attr.opts)
    struct_file = work_file(ctx, module + (".cmx" if native else ".cmo"))
    object = work_file(ctx, module + ".o") if native else None
    cmi = signature.cmi if signature else work_file(ctx, module + ".cmi")
    cmt = work_file(ctx, module + ".cmt") if "-bin-annot" in options else None
    run_compiler(
        ctx,
        "CompileOCamlModule",
        rewritten_source(ctx, module, ctx.file.struct),
        options,
        sigs,
        [struct_file] + [file for file in [object, None if signature else cmi, cmt] if file],
        cmi = signature.cmi if signature else None,
        native = native,
    )
    inlinable = signature.xmo if signature else "-opaque" not in options
    cmti = signature.cmti if signature else None
    return [
        DefaultInfo(
            files = depset([struct_file]),
            runfiles = ctx.runfiles(ctx.files.data).merge_all(merged.runfiles + [dep[DefaultInfo].default_runfiles for dep in ctx.attr.data]),
        ),
        OCamlModuleInfo(modname = module, cmi = cmi, cmti = cmti, struct = struct_file, cmt = cmt),
        OCamlDepsInfo(
            sigs = deps_depset([cmi] + ([struct_file] if native and inlinable else []), deps.sigs),
            cli_link_deps = deps_depset([struct_file], deps.cli_link_deps),
            archives = deps_depset(transitive = deps.archives),
            afiles = deps_depset(transitive = deps.afiles),
            ofiles = deps_depset([object] if object else [], deps.ofiles),
            paths = deps_depset([cmi.dirname], deps.paths),
            cc_dsos = deps_depset(transitive = deps.cc_dsos),
        ),
        cc_common.merge_cc_infos(cc_infos = merged.ccinfos),
        OutputGroupInfo(
            cmt = depset([cmt] if cmt else []),
            cmti = depset([cmti] if cmti else []),
            ofiles = depset([object] if object else []),
        ),
    ]

ocaml_module = rule(
    implementation = _ocaml_module_impl,
    doc = "Compiles one OCaml module.",
    attrs = COMPILE_ATTRS | {
        "struct": attr.label(allow_single_file = [".ml"], mandatory = True, doc = "The .ml file."),
        "sig": attr.label(allow_single_file = [".cmi", ".mli"], doc = "The .mli file, or the ocaml_signature target that compiles it."),
        "deps": attr.label_list(providers = [[OCamlDepsInfo], [CcInfo], [CcSharedLibraryInfo]], doc = "The OCaml targets the module names, and C libraries it links."),
        "data": attr.label_list(allow_files = True, doc = "Files the module reads at run time."),
        "cc_deps": attr.label_list(providers = [CcInfo], doc = "The C libraries the module's externals need."),
    },
    provides = [OCamlModuleInfo, OCamlDepsInfo, CcInfo],
    toolchains = [TOOLCHAIN_TYPE],
)
