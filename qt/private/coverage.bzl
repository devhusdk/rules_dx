"""LLVM coverage for qt_cc_test."""

visibility("private")

_OTHER_COMPILERS = ["gcc", "mingw-gcc", "msvc-cl"]

def qt_coverage_failure(compiler, llvm_maps):
    """Returns why qt_cc_test cannot collect coverage under compiler, or an empty string."""
    if compiler == "msvc-cl":
        return "qt_cc_test coverage needs an LLVM compiler (clang or clang-cl); the toolchain compiler is '%s'. Run without --collect_code_coverage or select an LLVM toolchain." % compiler
    if llvm_maps and compiler in _OTHER_COMPILERS:
        return "qt_cc_test coverage under the '%s' toolchain needs gcov coverage maps, but LLVM coverage features were added. Pass --compiler=%s." % (compiler, compiler)
    return ""
