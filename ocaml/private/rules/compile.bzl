"""What every OCaml compile rule shares: its attributes, its options, the ppx run and the compiler run."""

load(":deps.bzl", "deps_depset")
load(":providers.bzl", "OCamlExecutableInfo", "OCamlMemberInfo", "OCamlModuleInfo", "OCamlSignatureInfo")

visibility("private")

TOOLCHAIN_TYPE = Label("//ocaml:toolchain_type")

WORK_DIR = "__obazl/"

PATH_MAPPED = {"supports-path-mapping": ""}

_CANCELS = {"-no" + opt: opt for opt in ["-bin-annot", "-g", "-noassert", "-opaque", "-short-paths"]}

COMPILE_ATTRS = {
    "module_name": attr.string(doc = "The module name, capitalised."),
    "opts": attr.string_list(doc = "Compiler options; {} turn off the toolchain's option.".format(", ".join(_CANCELS))),
    "open": attr.label_list(providers = [OCamlModuleInfo], doc = "Modules opened before the source, in order."),
    "ppx": attr.label(executable = True, cfg = "exec", providers = [OCamlExecutableInfo], doc = "The program that rewrites the source before the compiler reads it, run with --dump-ast -o OUT -impl or -intf SRC like a ppxlib driver."),
    "ppx_args": attr.string_list(doc = "Arguments of the ppx."),
    "ppx_data": attr.label_list(allow_files = True, doc = "Files the ppx reads from the directory of the source."),
}

LIBRARY_ATTRS = {
    "library": attr.string(doc = "The library the module belongs to. Other modules of the library use the module's own name; the rest of the program reaches it through the library's module."),
}

_ALIAS_OPTS = ["-no-alias-deps", "-w", "-49"]

def compile_options(defaults, opts):
    """Returns defaults and opts without the options that an opt such as -no-opaque turns off."""
    off = [_CANCELS[opt] for opt in opts if opt in _CANCELS]
    return [opt for opt in defaults + opts if opt not in _CANCELS and opt not in off]

def capitalized(name):
    """Returns the module name OCaml gives a file or target name."""
    return name[:1].upper() + name[1:]

def member_info(ctx, name):
    """Returns the OCamlMemberInfo of the module name in the library of the target, or None without a library."""
    if not ctx.attr.library:
        return None
    library = capitalized(ctx.attr.library)
    return OCamlMemberInfo(library = library, name = name, modname = name if name == library else library + "__" + name)

def _include_dir(file):
    return file.dirname if file.extension == "cmi" else None

def work_file(ctx, name):
    """Declares one compiled file of the target."""
    return ctx.actions.declare_file(WORK_DIR + name)

def _stage(ctx, directory, files):
    staged = []
    for file in files:
        link = work_file(ctx, directory + "/" + file.basename)
        ctx.actions.symlink(output = link, target_file = file)
        staged.append(link)
    return staged

def _source_flag(src):
    return "-intf" if src.extension == "mli" else "-impl"

def rewritten_source(ctx, module, src):
    """Returns what the target's ppx makes of src, or src when the target has no ppx."""
    if not ctx.attr.ppx:
        return src
    name = module + "." + src.extension
    inputs = _stage(ctx, name + ".ppx", [src] + ctx.files.ppx_data) if ctx.files.ppx_data else [src]
    out = work_file(ctx, name)
    args = ctx.actions.args()
    if ctx.files.ppx_data:
        args.add("-loc-filename")
        args.add(src)
    args.add_all(ctx.attr.ppx_args)
    args.add("--dump-ast")
    args.add("-o", out)
    args.add(_source_flag(src), inputs[0])
    ctx.actions.run(
        executable = ctx.attr.ppx[DefaultInfo].files_to_run,
        arguments = [args],
        inputs = inputs,
        outputs = [out],
        mnemonic = "OcamlPpxTransform",
        progress_message = "Rewriting OCaml source %{output}",
        execution_requirements = PATH_MAPPED,
    )
    return out

def run_compiler(ctx, mnemonic, src, options, sigs, outputs, cmi = None, native = False, opens = [], original = None):
    """Compiles src to the first of outputs; native code also gets the C tools ocamlopt assembles with, which the launcher finds next to itself."""
    toolchain = ctx.toolchains[TOOLCHAIN_TYPE]
    env = toolchain.module_compile_env if native else struct(fixed = toolchain.compiler_env, mapped = [])
    launcher_args = ctx.actions.args()
    for value in env.mapped:
        launcher_args.add(value.file, format = value.format)
    args = ctx.actions.args()
    args.add_all(options)
    args.add_all(sigs, before_each = "-I", map_each = _include_dir, uniquify = True)
    args.add_all(opens, before_each = "-open")
    if cmi:
        args.add("-cmi-file", cmi)
    args.add("-c")
    args.add(_source_flag(src), src)
    args.add("-o", outputs[0])
    ctx.actions.run(
        executable = toolchain.compiler,
        arguments = [launcher_args, args],
        inputs = depset([src] + ([original] if original and original != src else []) + ([cmi] if cmi else []), transitive = [sigs, toolchain.compile_stdlib]),
        outputs = outputs,
        tools = depset(transitive = [toolchain.compiler_files] + ([toolchain.native_files] if native else [])),
        env = env.fixed,
        mnemonic = mnemonic,
        progress_message = "Compiling OCaml %{output}",
        execution_requirements = PATH_MAPPED,
        toolchain = TOOLCHAIN_TYPE,
    )

def compile_aliases(ctx, module, members):
    """Compiles a module that gives each of members its own name, without reading them, and returns its OCamlModuleInfo and the files a compile reads."""
    toolchain = ctx.toolchains[TOOLCHAIN_TYPE]
    native = toolchain.target == "sys"
    src = ctx.actions.declare_file(WORK_DIR + module + ".src/" + module + ".ml")
    names = {member.name: member.modname for member in members}
    ctx.actions.write(src, "".join(["module {} = {}\n".format(name, names[name]) for name in sorted(names)]))
    struct_file = work_file(ctx, module + (".cmx" if native else ".cmo"))
    object = work_file(ctx, module + toolchain.object_ext) if native else None
    cmi = work_file(ctx, module + ".cmi")
    options = (toolchain.module_compile_opts if native else []) + toolchain.compile_opts + _ALIAS_OPTS
    run_compiler(ctx, "CompileOcamlAliases", src, options, depset(), [struct_file] + ([object] if native else []) + [cmi], native = native)
    return struct(
        module = OCamlModuleInfo(modname = module, struct = struct_file, ofile = object),
        sigs = [cmi] + ([struct_file] if native else []),
    )

def source_scope(ctx, name, member, sigs):
    """Returns the sigs, options and opened modules a source of the target compiles with, and the modules to link; member's source gets the names of its siblings from the module name."""
    opens = [dep[OCamlModuleInfo].modname for dep in ctx.attr.open]
    siblings = [
        dep[OCamlMemberInfo]
        for dep in ctx.attr.deps
        if member and OCamlMemberInfo in dep and dep[OCamlMemberInfo].library == member.library
    ]
    if not siblings:
        return struct(sigs = deps_depset(transitive = sigs), opts = [], opens = opens, own = [], aliases = [])
    aliases = compile_aliases(ctx, name, siblings)
    return struct(sigs = deps_depset(aliases.sigs, sigs), opts = ["-no-alias-deps"], opens = opens + [name], own = aliases.sigs, aliases = [aliases.module])

def linked_files(modules):
    """Returns the .cmo or .cmx files and the .o files of the OCamlModuleInfo modules."""
    return struct(
        structs = [module.struct for module in modules],
        ofiles = [module.ofile for module in modules if module.ofile],
    )

def compile_signature(ctx, module, src, scope):
    """Compiles the .mli src and returns its OCamlSignatureInfo."""
    options = compile_options(ctx.toolchains[TOOLCHAIN_TYPE].compile_opts, ctx.attr.opts) + scope.opts
    cmi = work_file(ctx, module + ".cmi")
    cmti = work_file(ctx, module + ".cmti") if "-bin-annot" in options else None
    run_compiler(ctx, "CompileOcamlSignature", rewritten_source(ctx, module, src), options, scope.sigs, [cmi] + ([cmti] if cmti else []), opens = scope.opens, original = src)
    return OCamlSignatureInfo(cmi = cmi, cmti = cmti, xmo = "-opaque" not in options, aliases = scope.aliases)
