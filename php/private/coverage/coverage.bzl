"""The PHP that loads PCOV and the descriptor dx-runtime's php_coverage helper reads under coverage."""

load("//core:cells.bzl", "cell_setting")
load("//core:platform.bzl", "PLATFORM_LABELS", "platform_transition")
load("//core:platform_key.bzl", "except_on", "only_on")
load("//core/modules:platforms.bzl", "EMULATED_BY")
load("//php/private:php.bzl", "descriptor_line", "ini_flags", "rf_prefixed")
load("//php/private/toolchain:php.bzl", "TOOLCHAIN_TYPE")
load(":repos.bzl", "COVERAGE_EXTENSIONS", "COVERAGE_LIBRARIES")

visibility(["//php/private", "//php/tests"])

PhpPcovInfo = provider(
    doc = "A PHP that can load PCOV.",
    fields = {
        "extensions": "Shared extensions the interpreter loads before PCOV.",
        "files": "Depset of every file the interpreter needs at run time.",
        "interpreter": "The php executable.",
        "pcov": "The PCOV extension.",
    },
)

def coverage_descriptor(runner, autoload, pcov, php, ini, tokens, extensions = []):
    """Returns the descriptor of a php_test under coverage: dx-runtime running its php_coverage helper with vendor/autoload.php, PCOV, php, its extensions, its flags and the tokens."""
    lines = ["program=" + runner, "env=DX_RUNTIME_TOOL\tphp_coverage", "path=" + autoload, "path=" + pcov, "path=" + php, "arg=-n"]
    for extension in extensions:
        lines.extend(["arg=-d", descriptor_line(rf_prefixed("extension=", extension))])
    for flag in ini_flags(ini):
        lines.append("arg=" + flag)
    lines.append("arg=--")
    lines.extend([descriptor_line(token) for token in tokens])
    return "\n".join(lines) + "\n"

def _stage(ctx, file):
    staged = ctx.actions.declare_file(ctx.label.name + "/" + file.basename)
    ctx.actions.symlink(output = staged, target_file = file)
    return staged

def _php_pcov_runtime_impl(ctx):
    if ctx.file.interpreter:
        staged = [_stage(ctx, f) for f in [ctx.file.interpreter] + ctx.files.libraries]
        interpreter = staged[0]
        files = depset(staged, transitive = [depset(ctx.files.files)])
    else:
        php = ctx.toolchains[TOOLCHAIN_TYPE].php
        interpreter = php.interpreter
        files = php.files
    return [PhpPcovInfo(
        extensions = ctx.files.extensions,
        files = files,
        interpreter = interpreter,
        pcov = ctx.file.pcov,
    )]

php_pcov_runtime = rule(
    implementation = _php_pcov_runtime_impl,
    doc = "A PHP and the PCOV extension it loads; without interpreter, the PHP of the toolchain.",
    attrs = {
        "extensions": attr.label_list(allow_files = True, doc = "Shared extensions the interpreter loads before PCOV."),
        "files": attr.label(allow_files = True, doc = "Every file the interpreter needs at run time."),
        "interpreter": attr.label(allow_single_file = True, doc = "The php executable, when it is not the toolchain's."),
        "libraries": attr.label_list(allow_files = [".dll"], doc = "DLLs placed beside the interpreter, where Windows looks for them first."),
        "pcov": attr.label(mandatory = True, allow_single_file = True, doc = "The PCOV extension."),
    },
    provides = [PhpPcovInfo],
    toolchains = [TOOLCHAIN_TYPE],
)

def _emulated_php_pcov_runtime_impl(ctx):
    return [ctx.attr.runtime[0][PhpPcovInfo]]

_emulated_php_pcov_runtime = rule(
    implementation = _emulated_php_pcov_runtime_impl,
    doc = "The PCOV runtime of another platform, which the target platform runs under emulation.",
    attrs = {
        "platform": attr.label(mandatory = True, doc = "The platform the runtime is built for."),
        "runtime": attr.label(mandatory = True, cfg = platform_transition, providers = [PhpPcovInfo], doc = "The php_pcov_runtime of that platform."),
    },
    provides = [PhpPcovInfo],
)

def php_pcov_runtimes(name, coverage_cells, target_compatible_with):
    """Declares `name`: the PCOV runtime of the target cell under coverage, an empty filegroup otherwise; each `<name>_<cell>` runs only on its cell and `<name>_static` on the other PHP cells."""
    visibility = ["//:__subpackages__"]
    cases = {}
    for cell in sorted(coverage_cells):
        repo = "@dx_php_coverage_" + cell
        setting = cell_setting("//php/private/toolchain", cell)
        php_pcov_runtime(
            name = name + "_" + cell,
            extensions = [repo + "//:" + extension for extension in COVERAGE_EXTENSIONS],
            files = repo + "//:files",
            interpreter = repo + "//:php.exe",
            libraries = [repo + "//:" + library for library in COVERAGE_LIBRARIES] + [Label("//cc/private/toolchain:msvc_vcruntime")],
            pcov = repo + "//:php_pcov.dll",
            target_compatible_with = only_on([setting]),
            visibility = visibility,
        )
        cases[setting] = ":" + name + "_" + cell
    for cell, emulated in sorted(EMULATED_BY.items()):
        setting = cell_setting("//php/private/toolchain", cell)
        _emulated_php_pcov_runtime(
            name = name + "_" + cell,
            platform = PLATFORM_LABELS[emulated],
            runtime = ":" + name + "_" + emulated,
            target_compatible_with = only_on([setting]),
            visibility = visibility,
        )
        cases[setting] = ":" + name + "_" + cell
    php_pcov_runtime(
        name = name + "_static",
        pcov = "@dx_prebuilt//:pcov",
        target_compatible_with = target_compatible_with + except_on(cases),
        visibility = visibility,
    )
    cases["//conditions:default"] = ":" + name + "_static"
    native.alias(
        name = name + "_on",
        actual = select(cases),
        visibility = visibility,
    )
    native.filegroup(
        name = name + "_off",
        visibility = visibility,
    )
    native.alias(
        name = name,
        actual = select({
            Label("//core:coverage_on"): ":" + name + "_on",
            "//conditions:default": ":" + name + "_off",
        }),
        visibility = visibility,
    )
