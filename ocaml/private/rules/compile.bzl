"""What every OCaml compile rule shares: its attributes, its options, the ppx run and the compiler run."""

load(":providers.bzl", "OCamlExecutableInfo", "OCamlModuleInfo", "OCamlSignatureInfo")

visibility("private")

TOOLCHAIN_TYPE = Label("//ocaml:toolchain_type")

WORK_DIR = "__obazl/"

PATH_MAPPED = {"supports-path-mapping": ""}

_CANCELS = {"-no" + opt: opt for opt in ["-bin-annot", "-g", "-noassert", "-opaque", "-short-paths"]}

COMPILE_ATTRS = {
    "module_name": attr.string(doc = "The module name, capitalised."),
    "opts": attr.string_list(doc = "Compiler options; {} turn off the toolchain's option.".format(", ".join(_CANCELS))),
    "open": attr.label_list(providers = [OCamlModuleInfo], doc = "Modules opened before the source, in order."),
    "ppx": attr.label(executable = True, cfg = "exec", providers = [OCamlExecutableInfo], doc = "The program that rewrites the source before the compiler reads it."),
    "ppx_args": attr.string_list(doc = "Arguments of the ppx."),
    "ppx_data": attr.label_list(allow_files = True, doc = "Files the ppx reads from the directory of the source."),
}

def compile_options(defaults, opts):
    """Returns defaults and opts without the options that an opt such as -no-opaque turns off."""
    off = [_CANCELS[opt] for opt in opts if opt in _CANCELS]
    return [opt for opt in defaults + opts if opt not in _CANCELS and opt not in off]

def capitalized(name):
    """Returns the module name OCaml gives a file or target name."""
    return name[:1].upper() + name[1:]

def _include_dir(file):
    return file.path if file.is_directory else file.dirname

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
    args.add_all(ctx.attr.ppx_args)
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

def run_compiler(ctx, mnemonic, src, options, sigs, outputs, cmi = None, native = False):
    """Compiles src to the first of outputs; native code also gets the C tools ocamlopt assembles with, which the launcher finds next to itself."""
    toolchain = ctx.toolchains[TOOLCHAIN_TYPE]
    env = toolchain.module_compile_env if native else struct(fixed = toolchain.compiler_env, mapped = [])
    launcher_args = ctx.actions.args()
    for value in env.mapped:
        launcher_args.add(value.file, format = value.format)
    args = ctx.actions.args()
    args.add_all(options)
    args.add_all(sigs, before_each = "-I", expand_directories = False, map_each = _include_dir, uniquify = True)
    args.add_all([dep[OCamlModuleInfo].modname for dep in ctx.attr.open], before_each = "-open")
    if cmi:
        args.add("-cmi-file", cmi)
    args.add("-c")
    args.add(_source_flag(src), src)
    args.add("-o", outputs[0])
    ctx.actions.run(
        executable = toolchain.compiler,
        arguments = [launcher_args, args],
        inputs = depset([src] + ([cmi] if cmi else []), transitive = [sigs, toolchain.compile_stdlib]),
        outputs = outputs,
        tools = depset(transitive = [toolchain.compiler_files] + ([toolchain.native_files] if native else [])),
        env = env.fixed,
        mnemonic = mnemonic,
        progress_message = "Compiling OCaml %{output}",
        execution_requirements = PATH_MAPPED,
        toolchain = TOOLCHAIN_TYPE,
    )

def compile_signature(ctx, module, src, sigs):
    """Compiles the .mli src and returns its OCamlSignatureInfo."""
    options = compile_options(ctx.toolchains[TOOLCHAIN_TYPE].compile_opts, ctx.attr.opts)
    cmi = work_file(ctx, module + ".cmi")
    cmti = work_file(ctx, module + ".cmti") if "-bin-annot" in options else None
    run_compiler(ctx, "CompileOcamlSignature", rewritten_source(ctx, module, src), options, sigs, [cmi] + ([cmti] if cmti else []))
    return OCamlSignatureInfo(cmi = cmi, cmti = cmti, xmo = "-opaque" not in options)
