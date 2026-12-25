"""The `scala_deps` extension: the rules_scala toolchain and compiler repositories."""

load("@rules_scala//scala:toolchains.bzl", "scala_toolchains")

visibility("private")

def _scala_deps_impl(mctx):
    scala_toolchains(
        scala = True,
        scalatest = True,
    )
    return mctx.extension_metadata(reproducible = True)

scala_deps = module_extension(
    implementation = _scala_deps_impl,
    doc = "Declares the rules_scala Scala and ScalaTest toolchain repositories.",
)
