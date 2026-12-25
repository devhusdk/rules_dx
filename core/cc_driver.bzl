"""Choices by the option syntax of the C++ compiler; a Windows target can also use a compiler with GNU options."""

visibility("public")

CL_COMPILERS = ["clang-cl", "msvc-cl"]

def on_cl(yes, otherwise):
    """Returns a select of yes for a compiler that takes cl options and otherwise for every other one."""
    return select({Label("@rules_cc//cc/compiler:" + compiler): yes for compiler in CL_COMPILERS} | {"//conditions:default": otherwise})

def cxx_standard_flag(cc_toolchain, standard):
    """Returns the option of the toolchain's compiler that selects a C++ standard, such as c++17."""
    return ("/std:" if cc_toolchain.compiler in CL_COMPILERS else "-std=") + standard
