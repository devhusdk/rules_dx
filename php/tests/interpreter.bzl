"""The toolchain's PHP as a file, for tests that start the PHP scripts which actions run on it."""

load("//php/private/toolchain:php.bzl", "TOOLCHAIN_TYPE")

visibility(["//php/tests/..."])

def _php_interpreter_impl(ctx):
    return [DefaultInfo(files = ctx.toolchains[TOOLCHAIN_TYPE].php.files)]

php_interpreter = rule(
    implementation = _php_interpreter_impl,
    doc = "The php executable of the toolchain, which coverage does not replace.",
    toolchains = [TOOLCHAIN_TYPE],
)
