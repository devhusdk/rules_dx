"""The phar_sources rule: the PHP sources of a pinned phar, for the type checker."""

load("//php/private:providers.bzl", "PhpInfo")
load("//php/private/toolchain:php.bzl", "EXEC_TOOLCHAIN_TYPE")

visibility(["//php/private"])

def _phar_sources_impl(ctx):
    php = ctx.toolchains[EXEC_TOOLCHAIN_TYPE].php
    tree = ctx.actions.declare_directory(ctx.label.name + ".sources")
    ctx.actions.run(
        executable = php.interpreter,
        arguments = ["-n", ctx.file._driver.path, ctx.file.phar.path, ctx.attr.directory, tree.path],
        inputs = [ctx.file._driver, ctx.file.phar],
        tools = php.files,
        outputs = [tree],
        mnemonic = "PhpPharSources",
        progress_message = "Reading the PHP sources of %{label}",
        toolchain = EXEC_TOOLCHAIN_TYPE,
    )
    return [
        PhpInfo(
            autoload_files = depset(),
            package_files = depset([tree]),
            packages = depset(),
            transitive_srcs = depset(),
        ),
        DefaultInfo(files = depset([tree])),
    ]

phar_sources = rule(
    implementation = _phar_sources_impl,
    doc = "Copies the PHP files of one phar directory out, so that PHPStan knows the classes a script loads from the phar.",
    attrs = {
        "directory": attr.string(mandatory = True, doc = "The directory inside the phar."),
        "phar": attr.label(mandatory = True, allow_single_file = [".phar"], doc = "The phar to read."),
        "_driver": attr.label(allow_single_file = True, default = "phar_sources.php"),
    },
    provides = [PhpInfo],
    toolchains = [EXEC_TOOLCHAIN_TYPE],
)
