"""Choices by the option syntax of the C++ compiler; a Windows target can also use a compiler with GNU options."""

visibility("public")

CL_PATH_MAP_FEATURE = "cl_path_map"

CL_COMPILERS = ["clang-cl", "msvc-cl"]

def on_cl(yes, otherwise):
    """Returns a select of yes for a compiler that takes cl options and otherwise for every other one."""
    return select({Label("@rules_cc//cc/compiler:" + compiler): yes for compiler in CL_COMPILERS} | {"//conditions:default": otherwise})
