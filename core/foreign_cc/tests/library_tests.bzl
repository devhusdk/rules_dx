"""Unit tests for the attributes of libraries that another build system builds."""

load("@bazel_skylib//lib:unittest.bzl", "asserts", "unittest")
load("//core/foreign_cc:library.bzl", "foreign_library_error")

visibility("private")

def _output_without_source_impl(ctx):
    env = unittest.begin(ctx)
    asserts.equals(
        env,
        "cmake_library(name = \"zlib\"): out_static_libs names a file that the build makes, so also set lib_source to the filegroup of the project's source files",
        foreign_library_error("cmake_library", "zlib", {"out_static_libs": ["libz.a"], "srcs": ["CMakeLists.txt"]}),
    )
    asserts.equals(env, None, foreign_library_error("cmake_library", "zlib", {"srcs": ["CMakeLists.txt"]}))
    return unittest.end(env)

output_without_source_test = unittest.make(_output_without_source_impl)
