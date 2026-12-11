"""LLVM coverage for qt_cc_test."""

_LLVM_COMPILERS = ["clang", "clang-cl"]
_OTHER_COMPILERS = ["gcc", "mingw-gcc", "msvc-cl"]
_LLVM_FEATURES = ["llvm_coverage_map_format", "-gcc_coverage_map_format"]
_COMPILER_FLAG = str(Label("//cc:compiler"))

def _features(features, collect_code_coverage, compiler):
    if not collect_code_coverage:
        return features
    if "-coverage" in features or "-llvm_coverage_map_format" in features:
        return features
    if compiler and compiler not in _LLVM_COMPILERS:
        return features
    return features + [f for f in _LLVM_FEATURES if f not in features]

def _transition_impl(settings, _attr):
    compiler = "gcc" if settings[_COMPILER_FLAG] == "gcc" else settings["//command_line_option:compiler"] or ""
    return {"//command_line_option:features": _features(settings["//command_line_option:features"], settings["//command_line_option:collect_code_coverage"], compiler)}

QT_COVERAGE_TRANSITION = transition(
    implementation = _transition_impl,
    inputs = ["//command_line_option:features", "//command_line_option:collect_code_coverage", "//command_line_option:compiler", _COMPILER_FLAG],
    outputs = ["//command_line_option:features"],
)

QtCoverageProbeInfo = provider(doc = "Whether LLVM coverage maps are enabled in the qt_cc_test configuration.", fields = {"llvm": "True when llvm_coverage_map_format is a feature."})

def _probe_impl(ctx):
    return [QtCoverageProbeInfo(llvm = "llvm_coverage_map_format" in ctx.features)]

qt_coverage_probe = rule(implementation = _probe_impl, doc = "Reports whether LLVM coverage maps are enabled in the test configuration.")

def qt_coverage_failure(compiler, llvm_maps):
    """Returns why qt_cc_test cannot collect coverage under compiler, or an empty string."""
    if compiler == "msvc-cl":
        return "qt_cc_test coverage needs an LLVM compiler (clang or clang-cl); the toolchain compiler is '%s'. Run without --collect_code_coverage or select an LLVM toolchain." % compiler
    if llvm_maps and compiler in _OTHER_COMPILERS:
        return "qt_cc_test coverage under the '%s' toolchain needs gcov coverage maps, but LLVM coverage features were added. Pass --compiler=%s." % (compiler, compiler)
    return ""
