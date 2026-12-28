"""The hermetic_launcher build and the toolchain that serves its binaries to the rules that use the module."""

visibility("private")

_VERSION = "hermetic-launcher-dx"

_COMPILE_FLAGS = [
    "-Oz",
    "-ffreestanding",
    "-fno-stack-protector",
    "-fomit-frame-pointer",
    "-ffunction-sections",
    "-fdata-sections",
    "-fno-unwind-tables",
    "-fno-asynchronous-unwind-tables",
    "-fno-ident",
]

_CXX_FLAGS = [
    "-std=c++14",
    "-fno-exceptions",
    "-fno-rtti",
]

_WINDOWS_COMPILE_FLAGS = ["-mno-incremental-linker-compatible"]

_MACOS_LINK_FLAGS = [
    "-platform_version",
    "macos",
    "11.0",
    "11.0",
    "-adhoc_codesign",
    "-no_uuid",
    "-dead_strip",
    "-fixup_chains",
    "-no_function_starts",
    "-x",
]

_WINDOWS_LINK_FLAGS = [
    "/entry:start_windows",
    "/subsystem:console",
    "/opt:ref,icf",
    "/timestamp:0",
    "/nodefaultlib",
]

_PLATFORMS = {
    "linux_arm64": struct(os = "linux", triple = "aarch64-linux-gnu"),
    "linux_x86_64": struct(os = "linux", triple = "x86_64-linux-gnu"),
    "macos_arm64": struct(arch = "arm64", os = "macos", triple = "arm64-apple-macos11"),
    "macos_x86_64": struct(arch = "x86_64", os = "macos", triple = "x86_64-apple-macos11"),
    "windows_arm64": struct(arch = "arm64", os = "windows", triple = "aarch64-pc-windows-msvc"),
    "windows_x86_64": struct(arch = "i386:x86-64", os = "windows", triple = "x86_64-pc-windows-msvc"),
}

def _import_library_impl(ctx):
    args = ctx.actions.args()
    args.add("-m", _PLATFORMS[ctx.attr.platform].arch)
    args.add("-d", ctx.file.definition)
    args.add("-l", ctx.outputs.out)
    ctx.actions.run(
        executable = ctx.file._dlltool,
        arguments = [args],
        inputs = [ctx.file.definition],
        outputs = [ctx.outputs.out],
        mnemonic = "DxNativeLauncherImportLibrary",
        progress_message = "Writing import library %{output}",
    )

import_library = rule(
    implementation = _import_library_impl,
    doc = "Writes the import library of a system DLL from its module definition file.",
    attrs = {
        "definition": attr.label(allow_single_file = [".def"], mandatory = True),
        "out": attr.output(mandatory = True),
        "platform": attr.string(mandatory = True, values = [key for key, platform in _PLATFORMS.items() if platform.os == "windows"]),
        "_dlltool": attr.label(allow_single_file = True, cfg = "exec", default = "@llvm//tools:llvm-dlltool"),
    },
)

def _templates_header(templates):
    return "\n".join([
        "#define HL_VERSION \"%s\"" % _VERSION,
        "struct Template {",
        "  const byte *data;",
        "  usize size;",
        "};",
        "extern \"C\" const Template templates[%d];" % len(templates),
        "",
    ])

def _templates_source(templates):
    lines = []
    for index, template in enumerate(templates):
        lines += [
            "static const unsigned char template%d[] = {" % index,
            "#embed \"%s\"" % template.basename,
            "};",
        ]
    lines += [
        "const struct {",
        "  const unsigned char *data;",
        "  __SIZE_TYPE__ size;",
        "} templates[] = {",
    ]
    lines += ["  {template%d, sizeof(template%d)}," % (index, index) for index in range(len(templates))]
    return "\n".join(lines + ["};", ""])

def _compile(ctx, platform, src, compiled, inputs, args):
    common = ctx.actions.args()
    common.add(platform.triple, format = "--target=%s")
    common.add_all(_COMPILE_FLAGS)
    if platform.os == "windows":
        common.add_all(_WINDOWS_COMPILE_FLAGS)
    args.add("-c", src)
    args.add("-o", compiled)
    ctx.actions.run(
        executable = ctx.file._clang,
        arguments = [common, args],
        inputs = [src] + inputs,
        outputs = [compiled],
        mnemonic = "DxNativeLauncherCompile",
        progress_message = "Compiling native launcher %{output}",
    )
    return compiled

def _compile_templates(ctx, platform):
    out = ctx.outputs.out
    source = ctx.actions.declare_file(out.basename + ".templates.c", sibling = out)
    ctx.actions.write(source, _templates_source(ctx.files.templates))
    args = ctx.actions.args()
    args.add("-std=c23")
    args.add_all(ctx.files.templates, format_each = "--embed-dir=%s", map_each = _dirname, uniquify = True)
    compiled = ctx.actions.declare_file(out.basename + ".templates.o", sibling = out)
    return _compile(ctx, platform, source, compiled, ctx.files.templates, args)

def _compile_launcher(ctx, platform):
    out = ctx.outputs.out
    inputs = list(ctx.files.hdrs)
    args = ctx.actions.args()
    args.add_all(_CXX_FLAGS)
    args.add_all(ctx.files.hdrs, before_each = "-I", map_each = _dirname, uniquify = True)
    objects = []
    if ctx.files.templates:
        header = ctx.actions.declare_file(out.basename + ".include/templates.h", sibling = out)
        ctx.actions.write(header, _templates_header(ctx.files.templates))
        args.add_all([header], before_each = "-I", map_each = _dirname)
        inputs.append(header)
        objects.append(_compile_templates(ctx, platform))
    args.add("-DHL_LARGE=%d" % int(ctx.attr.large))
    compiled = ctx.actions.declare_file(out.basename + ".o", sibling = out)
    return [_compile(ctx, platform, ctx.file.src, compiled, inputs, args)] + objects

def _dirname(file):
    return file.dirname

def _link(ctx, platform, objects, linked):
    args = ctx.actions.args()
    inputs = objects + ctx.files.libs
    if platform.os == "windows":
        args.add_all(["-flavor", "link"] + _WINDOWS_LINK_FLAGS)
        args.add(linked, format = "/out:%s")
    elif platform.os == "macos":
        args.add_all(["-flavor", "darwin", "-arch", platform.arch] + _MACOS_LINK_FLAGS)
        args.add("-o", linked)
    else:
        args.add_all(["-flavor", "gnu", "-static", "--gc-sections", "--icf=all", "-s", "--no-rosegment"])
        if ctx.file.linker_script:
            args.add("-T", ctx.file.linker_script)
            inputs.append(ctx.file.linker_script)
        args.add("-o", linked)
    args.add_all(objects)
    args.add_all(ctx.files.libs)
    ctx.actions.run(
        executable = ctx.file._lld,
        arguments = [args],
        inputs = inputs,
        outputs = [linked],
        mnemonic = "DxNativeLauncherLink",
        progress_message = "Linking native launcher %{output}",
    )

def _launcher_image_impl(ctx):
    platform = _PLATFORMS[ctx.attr.platform]
    out = ctx.outputs.out
    objects = _compile_launcher(ctx, platform)
    if platform.os != "linux":
        _link(ctx, platform, objects, out)
        return
    linked = ctx.actions.declare_file(out.basename + ".sections", sibling = out)
    _link(ctx, platform, objects, linked)
    args = ctx.actions.args()
    args.add("--strip-sections")
    args.add("-o", out)
    args.add(linked)
    ctx.actions.run(
        executable = ctx.file._strip,
        arguments = [args],
        inputs = [linked],
        outputs = [out],
        mnemonic = "DxNativeLauncherStrip",
        progress_message = "Stripping native launcher %{output}",
    )

launcher_image = rule(
    implementation = _launcher_image_impl,
    doc = "Builds one hermetic_launcher binary: a launcher template, or a finalizer that accepts only the launcher templates it embeds.",
    attrs = {
        "hdrs": attr.label_list(allow_files = [".h"], mandatory = True),
        "large": attr.bool(doc = "Whether the template has room for long arguments and an environment."),
        "libs": attr.label_list(allow_files = [".lib", ".tbd"]),
        "linker_script": attr.label(allow_single_file = [".ld"]),
        "out": attr.output(mandatory = True),
        "platform": attr.string(mandatory = True, values = _PLATFORMS.keys()),
        "src": attr.label(allow_single_file = [".cc"], mandatory = True),
        "templates": attr.label_list(allow_files = True, doc = "The launcher templates that a finalizer accepts."),
        "_clang": attr.label(allow_single_file = True, cfg = "exec", default = "@llvm//tools:clang"),
        "_lld": attr.label(allow_single_file = True, cfg = "exec", default = "@llvm//tools:lld"),
        "_strip": attr.label(allow_single_file = True, cfg = "exec", default = "@llvm//tools:llvm-strip"),
    },
)

def _stub_toolchain_impl(ctx):
    return platform_common.ToolchainInfo(
        finalizer_info = struct(finalizer = ctx.file.finalizer),
        templatetoolchaininfo = struct(
            large_template_exe = ctx.file.large_template,
            template_exe = ctx.file.template,
        ),
    )

stub_toolchain = rule(
    implementation = _stub_toolchain_impl,
    doc = "Provides our launcher templates, and the one finalizer that accepts them, to the rules that use the hermetic_launcher module.",
    attrs = {
        "finalizer": attr.label(allow_single_file = True, cfg = "exec", mandatory = True),
        "large_template": attr.label(allow_single_file = True, cfg = "exec", mandatory = True),
        "template": attr.label(allow_single_file = True, cfg = "exec", mandatory = True),
    },
)
