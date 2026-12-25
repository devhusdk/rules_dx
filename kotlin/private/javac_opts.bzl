"""The javac options of the Java sources in a Kotlin target."""

load("@rules_kotlin//src/main/starlark/core/options:opts.javac.bzl", "JavacOptions")
load("//java/private:kwargs.bzl", "JAVA_LINT")

visibility("private")

def _kotlin_javac_options_impl(ctx):
    base = ctx.attr.base[JavacOptions]
    fields = {field: getattr(base, field) for field in dir(base) if field not in ["to_json", "to_proto"]}
    if not base.x_lint and base.warn != "off":
        fields["x_lint"] = [JAVA_LINT + ",-options"]
    return [JavacOptions(**fields)]

kotlin_javac_options = rule(
    implementation = _kotlin_javac_options_impl,
    doc = "The javac options of base, plus the lint of java_library unless base picks its own lint or turns warnings off. The options lint is off: it reports the default Java 8 target of the Kotlin rules, not the sources.",
    attrs = {"base": attr.label(mandatory = True, providers = [JavacOptions], doc = "The kt_javac_options to start from.")},
    provides = [JavacOptions],
)
