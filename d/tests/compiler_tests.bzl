"""Analysis tests that D code compiles with the LDC that rules_dx builds, and that LDC with the upstream one."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")
load("//d/private:kwargs.bzl", "D_COMPATIBLE_WITH")
load("//d/private/toolchain:archives.bzl", "COMPILER_DIR")

visibility("private")

_TYPE = str(Label("//d:toolchain_type"))

_CompilersInfo = provider(doc = "The ldc2 programs the D toolchain can start.", fields = {"built": "Whether each one is built by rules_dx."})

def _compilers_impl(ctx):
    files = ctx.toolchains[_TYPE].d_toolchain_info.d_compiler[DefaultInfo].default_runfiles.files.to_list()
    return [_CompilersInfo(built = ["/" + COMPILER_DIR + "/bin/" in f.path for f in files if f.basename in ["ldc2", "ldc2.exe"]])]

_compilers = rule(
    implementation = _compilers_impl,
    doc = "Reports the ldc2 programs of the resolved D toolchain.",
    toolchains = [_TYPE],
)

def _built_impl(env, target):
    asserts.equals(env, [True], target[_CompilersInfo].built)

_built_test = target_test(_built_impl)

def _bootstrap_impl(env, target):
    asserts.equals(env, [False], target[_CompilersInfo].built)

_bootstrap_test = target_test(_bootstrap_impl, config_settings = {str(Label("//d/private/settings:bootstrap")): True})

def d_compiler_tests(name, size):
    """Declares the tests of the compiler that the D toolchain of this host starts, with and without the bootstrap setting."""
    _compilers(name = name + "_programs", tags = ["manual"])
    for case, test in {"bootstrap": _bootstrap_test, "built": _built_test}.items():
        test(
            name = "{}_{}_test".format(name, case),
            size = size,
            target_compatible_with = D_COMPATIBLE_WITH,
            target_under_test = ":" + name + "_programs",
        )
