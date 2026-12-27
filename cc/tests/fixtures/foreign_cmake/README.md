# foreign_cmake fixture

Builds a pinned zlib with `cmake_library` for Linux x86_64 and Windows x64,
and cross-compiled for Linux arm64.

CMake, Ninja and the C toolchains come from Bazel toolchains. The one ambient
tool is `bash`: rules_foreign_cc runs its generated build script with the host
shell and has no shell toolchain to declare it through.

The arm64 cell runs CMake with `--trace-expand` so its log shows
`CMAKE_CROSSCOMPILING`. The arm64 cross targets build on Linux x86_64 hosts
only.

`unknown_generator_test` checks that `-GBogus` fails analysis with a clear
message and no fallback generator.

`missing_cmake_toolchain_test` resolves an optional CMake toolchain probe on a
riscv64 exec platform, which has no pinned CMake, and expects a "No toolchain
found" failure instead of a CMake from the host.
`cmake_toolchain_present_test` is the positive control on the host.

`zlib_arm64_wrong_arch_link` runs the x86_64 toolchain's link command over the
arm64 `libz.a` with `--whole-archive` and keeps the linker output and exit code
in a log. `foreign_cmake_cross_test` checks that lld rejects the archive.

`zlib_log_gcc` rebuilds the same log with `compiler = "gcc"`.
`foreign_cmake_log_test` reads it through `zlib_log_gcc_copy` to check that
switching compilers reconfigures CMake instead of reusing a stale cache.

On windows_x86_64, `zlib_windows_static_test` and `zlib_windows_shared_test`
build zlib with the compiler of the build, clang-cl by default.
`zlib_msvc_static_cl_test`, `zlib_msvc_shared_cl_test` and `zlib_msvc_log_cl`
do the same with cl.exe. `foreign_cmake_msvc_log_test` checks the MSVC
identification and the `/MD` flag in the CMake log.
