"""Analysis tests that a Windows Qt target is compatible exactly when its C++ toolchain is MSVC."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load("//qt/private:cells.bzl", "QT_COMPATIBLE_WITH")

visibility("private")

_QT_WINDOWS = str(Label("//qt:qt_windows_x86_64"))
_WINDOWS = str(Label("//tools/platforms:windows_x86_64"))

_CellInfo = provider(
    doc = "What a Qt target resolves in its configuration.",
    fields = {
        "compatible": "Whether QT_COMPATIBLE_WITH accepts the configuration.",
        "msvc": "Whether the configuration selects the MSVC toolchain.",
    },
)

def _probe_impl(ctx):
    return [_CellInfo(compatible = not ctx.attr.compat, msvc = ctx.attr.msvc)]

_cell_probe = rule(
    implementation = _probe_impl,
    attrs = {
        "compat": attr.label_list(),
        "msvc": attr.bool(),
    },
)

def _cell_impl(ctx):
    env = analysistest.begin(ctx)
    cell = analysistest.target_under_test(env)[_CellInfo]
    asserts.equals(env, ctx.attr.msvc, cell.msvc, "selects the MSVC toolchain")
    asserts.equals(env, ctx.attr.msvc, cell.compatible, "accepts Qt targets")
    return analysistest.end(env)

def _make(platform, compiler, target_compiler):
    return platform_analysistest(
        _cell_impl,
        attrs = {"msvc": attr.bool(mandatory = True)},
        config_settings = {
            "//command_line_option:platforms": platform,
            str(Label("//cc:compiler")): compiler,
            str(Label("//cc:target_compiler")): target_compiler,
        },
    )

_qt_platform_test = _make(_QT_WINDOWS, compiler = "llvm", target_compiler = "llvm")
_target_msvc_test = _make(_WINDOWS, compiler = "llvm", target_compiler = "msvc")
_global_msvc_test = _make(_WINDOWS, compiler = "msvc", target_compiler = "")
_target_llvm_test = _make(_WINDOWS, compiler = "msvc", target_compiler = "llvm")

def qt_cell_tests(name):
    """Declares a probe carrying QT_COMPATIBLE_WITH and checks it per Windows platform and compiler."""
    probe = name + "_probe"
    _cell_probe(
        name = probe,
        compat = QT_COMPATIBLE_WITH,
        msvc = select({
            "//cc:msvc_selected": True,
            "//conditions:default": False,
        }),
        tags = ["manual"],
    )
    _qt_platform_test(name = name + "_qt_platform", target_under_test = ":" + probe, msvc = True, size = "small")
    _target_msvc_test(name = name + "_target_msvc", target_under_test = ":" + probe, msvc = True, size = "small")
    _global_msvc_test(name = name + "_global_msvc", target_under_test = ":" + probe, msvc = True, size = "small")
    _target_llvm_test(name = name + "_target_llvm", target_under_test = ":" + probe, msvc = False, size = "small")
    native.test_suite(
        name = name,
        tests = [
            ":" + name + "_qt_platform",
            ":" + name + "_target_msvc",
            ":" + name + "_global_msvc",
            ":" + name + "_target_llvm",
        ],
    )
