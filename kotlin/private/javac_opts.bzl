"""The javac options of the Java sources in a Kotlin target."""

load("@rules_kotlin//kotlin/internal:opts.bzl", "KotlincOptions")
load("@rules_kotlin//src/main/starlark/core/options:opts.javac.bzl", "JavacOptions")
load("//java/private:kwargs.bzl", "JAVA_LINT")

visibility("private")

_KT_TOOLCHAIN_TYPE = "@rules_kotlin//kotlin/internal:kt_toolchain_type"

def _jvm_target(ctx):
    toolchain = ctx.toolchains[_KT_TOOLCHAIN_TYPE]
    kotlinc = ctx.attr.kotlinc_opts[KotlincOptions] if ctx.attr.kotlinc_opts else toolchain.kotlinc_options
    return getattr(kotlinc, "jvm_target", None) or toolchain.jvm_target

def _kotlin_javac_options_impl(ctx):
    base = ctx.attr.base[JavacOptions]
    fields = {field: getattr(base, field) for field in dir(base) if field not in ["to_json", "to_proto"]}
    if not base.x_lint and base.warn != "off":
        fields["x_lint"] = [JAVA_LINT]
    release = ctx.attr.release
    if release and base.release == "default" and not base.add_exports and _jvm_target(ctx) in [None, "", release]:
        fields["release"] = release
    return [JavacOptions(**fields)]

kotlin_javac_options = rule(
    implementation = _kotlin_javac_options_impl,
    doc = "The javac options of base, plus the lint of java_library unless base picks its own lint or turns warnings off, and release unless javac would refuse it or the Kotlin sources target another level.",
    attrs = {
        "base": attr.label(mandatory = True, providers = [JavacOptions], doc = "The kt_javac_options to start from."),
        "kotlinc_opts": attr.label(providers = [KotlincOptions], doc = "The kt_kotlinc_options of the target, else the toolchain's apply."),
        "release": attr.string(doc = "The --release of the Java sources, empty for none."),
    },
    toolchains = [_KT_TOOLCHAIN_TYPE],
    provides = [JavacOptions],
)
