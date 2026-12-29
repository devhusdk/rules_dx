"""Unit tests for the clang_syntax argv rewrite."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_cc//cc:cc_library.bzl", "cc_library")
load("//cc/private:clang_syntax.bzl", "clang_syntax_argv", "clang_syntax_aspect", "clang_syntax_source", "clang_tidy_argv", "cuda_include_dirs", "cuda_tidy_argv", "header_language_flags", "staged_tidy_diagnostics")
load("//cc/private/toolchain:bindings.bzl", "cc_compiler_identity")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")

visibility("private")

_CLANG = "external/llvm/bin/clang"

_LLVM = cc_compiler_identity("clang", "x86_64-unknown-linux-gnu")
_GCC = cc_compiler_identity("gcc", "x86_64-linux-gnu")
_CL = cc_compiler_identity("msvc-cl", "x86_64-pc-windows-msvc")
_CLANG_CL = cc_compiler_identity("clang-cl", "x86_64-pc-windows-msvc")
_UNKNOWN = cc_compiler_identity("", "")

def _runs(argv, run):
    return any([argv[i:i + len(run)] == run for i in range(len(argv) - len(run) + 1)])

def _rewrite(argv, src = "a.c", identity = _LLVM):
    return clang_syntax_argv(argv, src, identity)

def _sdk_flag_follows_xclang(argv):
    flag = "-target-sdk-version=13.0"
    return flag in argv and argv[argv.index(flag) - 1] == "-Xclang"

def clang_syntax_unit_tests(name, **kwargs):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "clang-tidy logs of owned sources outside the lint stage are dropped",
                staged_tidy_diagnostics(
                    struct(tidy_diagnostics = ["m.log", "mm.log", "h.log", "gen.log"], tidy_sources = ["p/a.m", "p/b.mm", "p/a.h", "bazel-out/p/moc.cpp"]),
                    ["p/a.h"],
                    {"p/a.m": True, "p/b.mm": True, "p/a.h": True},
                ),
                ["h.log", "gen.log"],
            ),
            expect_equal(
                "CUDA: nvcc flags are translated to clang -x cuda with the toolkit root",
                cuda_tidy_argv("tidy", ["external/cuda/bin/nvcc", "-Iinc", "-DX=1", "-Xcompiler", "-fPIC,-isystem/x", "-gencode", "arch=compute_80,code=sm_80", "-rdc=true", "-std=c++17", "-c", "a.cu", "-o", "a.o"], "a.cu").argv,
                ["tidy", "--header-filter=", "--use-color=false", "a.cu", "--", "-x", "cuda", "--cuda-host-only", "-nocudalib", "-Wno-unknown-cuda-version", "-Wno-builtin-macro-redefined", "--cuda-path=external/cuda", "-Iinc", "-DX=1", "-isystem/x", "-std=c++17"],
            ),
            expect_equal(
                "CUDA: separated host flags keep their value from the next -Xcompiler argument",
                [
                    _runs(argv, run)
                    for argv in [cuda_tidy_argv("tidy", ["external/cuda/bin/nvcc", "-Xcompiler", "-target", "-Xcompiler", "x86_64-linux-gnu", "-Xcompiler", "-nostdlibinc", "-Xcompiler", "-isystem", "-Xcompiler", "libcxx/include", "-Xcompiler", "-stdlib++-isystemlibcxx/include/c++/v1", "-Xcompiler", "-Xclang", "-Xcompiler", "-internal-externc-isystem", "-Xcompiler", "-Xclang", "-Xcompiler", "glibc/include", "-Xcompiler", "-Wall", "-Xcompiler", "--sysroot=/dev/null", "-c", "a.cu"], "a.cu").argv]
                    for run in [["-target", "x86_64-linux-gnu"], ["-nostdlibinc"], ["-isystem", "libcxx/include"], ["-stdlib++-isystemlibcxx/include/c++/v1"], ["-Xclang", "-internal-externc-isystem", "-Xclang", "glibc/include"], ["--sysroot=/dev/null"]]
                ],
                [True, True, True, True, True, True],
            ),
            expect_equal(
                "CUDA: extra header directories become -isystem flags",
                _runs(cuda_tidy_argv("tidy", ["external/cuda/bin/nvcc", "-c", "a.cu"], "a.cu", extra_includes = ["external/curand/include"]).argv, ["-isystem", "external/curand/include"]),
                True,
            ),
            expect_equal(
                "CUDA: the toolkit version follows -Xclang so kernel launches use the new launch API",
                _sdk_flag_follows_xclang(cuda_tidy_argv("tidy", ["external/cuda/bin/nvcc", "-c", "a.cu"], "a.cu", sdk_version = "13.0").argv),
                True,
            ),
            expect_equal(
                "CUDA: no toolkit version passes no -target-sdk-version",
                [a for a in cuda_tidy_argv("tidy", ["external/cuda/bin/nvcc", "-c", "a.cu"], "a.cu").argv if "-target-sdk-version" in a],
                [],
            ),
            expect_equal(
                "CUDA: a header parsed as the main file does not warn about #pragma once",
                "-Wno-pragma-once-outside-header" in cuda_tidy_argv("tidy", ["external/cuda/bin/nvcc", "-c", "a.cuh"], "a.cuh").argv,
                True,
            ),
            expect_equal(
                "clang-tidy takes the config file right after the executable",
                clang_tidy_argv("tidy", [_CLANG, "-c", "a.c"], "a.c", _LLVM, "q/.clang-tidy").argv[:6],
                ["tidy", "--config-file=q/.clang-tidy", "--header-filter=", "--use-color=false", "a.c", "--"],
            ),
            expect_equal(
                "CUDA clang-tidy takes the config file right after the executable",
                cuda_tidy_argv("tidy", ["external/cuda/bin/nvcc", "-c", "a.cu"], "a.cu", "q/.clang-tidy").argv[:6],
                ["tidy", "--config-file=q/.clang-tidy", "--header-filter=", "--use-color=false", "a.cu", "--"],
            ),
            expect_equal(
                "clang-tidy reports no header findings",
                clang_tidy_argv("tidy", [_CLANG, "-c", "a.c"], "a.c", _LLVM).argv.index("--header-filter=") < clang_tidy_argv("tidy", [_CLANG, "-c", "a.c"], "a.c", _LLVM).argv.index("a.c"),
                True,
            ),
            expect_equal(
                "clang-tidy gets the source then -- then the compile flags",
                clang_tidy_argv("tidy", [_CLANG, "-DX=1", "-c", "a.c", "-o", "a.o"], "a.c", _LLVM).argv,
                ["tidy", "--header-filter=", "--use-color=false", "a.c", "--", "-DX=1", "-fno-caret-diagnostics", "-fno-color-diagnostics"],
            ),
            expect_equal(
                "clang-tidy drops gcc-only flags under gcc",
                clang_tidy_argv("tidy", ["/usr/bin/gcc", "-fno-canonical-system-headers", "-DX=1", "-c", "a.c"], "a.c", _GCC).argv,
                ["tidy", "--header-filter=", "--use-color=false", "a.c", "--", "-DX=1", "-c", "-Wno-unknown-warning-option"],
            ),
            expect_equal(
                "clang-tidy keeps Apple placeholders for the runner and Objective-C flags",
                _runs(clang_tidy_argv("tidy", ["wrapped_clang", "-isysroot", "__BAZEL_XCODE_SDKROOT__", "-fobjc-arc", "-c", "pkg/a.m"], "pkg/a.m", _LLVM).argv, ["-isysroot", "__BAZEL_XCODE_SDKROOT__", "-fobjc-arc"]),
                True,
            ),
            expect_equal(
                "clang-tidy gets its own resource dir when the compile command names none",
                "-resource-dir=external/llvm/lib/clang/21" in clang_tidy_argv("tidy", ["wrapped_clang", "-fobjc-arc", "-c", "pkg/a.m"], "pkg/a.m", _LLVM, resource_dir = "external/llvm/lib/clang/21").argv,
                True,
            ),
            expect_equal(
                "clang-tidy keeps the resource dir of the compile command",
                [arg for arg in clang_tidy_argv("tidy", [_CLANG, "-resource-dir=r", "-c", "a.c"], "a.c", _LLVM, resource_dir = "t").argv if arg.startswith("-resource-dir")],
                ["-resource-dir=r"],
            ),
            expect_equal(
                "CUDA: clang-tidy gets its own resource dir when the compile command names none",
                [arg for arg in cuda_tidy_argv("tidy", ["external/cuda/bin/nvcc", "-c", "a.cuh"], "a.cuh", resource_dir = "t").argv if arg.startswith("-resource-dir")],
                ["-resource-dir=t"],
            ),
            expect_equal(
                "CUDA: clang-tidy keeps the resource dir of the compile command",
                [arg for arg in cuda_tidy_argv("tidy", ["external/cuda/bin/nvcc", "-Xcompiler", "-resource-dir=r", "-c", "a.cu"], "a.cu", resource_dir = "t").argv if arg.startswith("-resource-dir")],
                ["-resource-dir=r"],
            ),
            expect_equal(
                "-c becomes -fsyntax-only and output flags are dropped",
                _rewrite([_CLANG, "-MD", "-MF", "a.d", "-DX=1", "-c", "a.c", "-o", "a.o"]).argv,
                [_CLANG, "-DX=1", "-fsyntax-only", "a.c", "-fno-caret-diagnostics", "-fno-color-diagnostics"],
            ),
            expect_equal(
                "the compile checks layering, so the replay reads no module maps that path mapping rewrote",
                _rewrite([_CLANG, "-Xclang", "-fmodule-map-file-home-is-cwd", "-fmodules-strict-decluse", "-fmodules-decluse", "-fmodule-name=//p:a", "-fmodule-map-file=bazel-out/k8/bin/p/a.cppmap", "-c", "a.c"]).argv,
                [_CLANG, "-Xclang", "-fmodule-map-file-home-is-cwd", "-fsyntax-only", "a.c", "-fno-caret-diagnostics", "-fno-color-diagnostics"],
            ),
            expect_equal(
                "layering flags passed through -Xclang leave no -Xclang behind",
                _rewrite([_CLANG, "-fmodules-strict-decluse", "-Wprivate-header", "-Xclang", "-fmodule-name=//p:a", "-Xclang", "-fmodule-map-file=bazel-out/k8/bin/p/a.cppmap", "-Xclang", "-fmodule-map-file=bazel-out/k8/bin/p/b.cppmap", "-c", "a.c"]).argv,
                [_CLANG, "-Wprivate-header", "-fsyntax-only", "a.c", "-fno-caret-diagnostics", "-fno-color-diagnostics"],
            ),
            expect_equal(
                "serialized diagnostics and color are dropped",
                _rewrite([_CLANG, "--serialize-diagnostics", "a.dia", "-fcolor-diagnostics", "-c", "a.c"]).argv,
                [_CLANG, "-fsyntax-only", "a.c", "-fno-caret-diagnostics", "-fno-color-diagnostics"],
            ),
            expect_equal(
                "arguments with spaces survive untouched",
                "-DMSG=hello world" in _rewrite([_CLANG, "-DMSG=hello world", "-c", "a.c"]).argv,
                True,
            ),
            expect_equal(
                "gcc gets the gcc diagnostic flags",
                _rewrite(["/usr/bin/gcc", "-c", "a.c", "-o", "a.o"], "a.c", _GCC).argv,
                ["/usr/bin/gcc", "-fsyntax-only", "-c", "a.c", "-fno-diagnostics-show-caret", "-fdiagnostics-color=never"],
            ),
            expect_equal(
                "a header with -x replays as given",
                _runs(_rewrite([_CLANG, "-x", "c++-header", "-c", "a.h"], "a.h").argv, ["-x", "c++-header", "-fsyntax-only"]),
                True,
            ),
            expect_equal(
                "copts response files are rejected",
                _rewrite([_CLANG, "@a.params", "-c", "a.c"]).error,
                "response files in copts are not supported (found @a.params)",
            ),
            expect_equal(
                "cl.exe replays with /Zs, drops output flags and reports columns",
                _rewrite(["cl.exe", "/nologo", "/DX=1", "/c", "a.c", "/Foa.obj", "/Fdv.pdb", "-showIncludes", "/sourceDependencies", "a.json", "/I", "inc"], "a.c", _CL).argv,
                ["cl.exe", "/nologo", "/DX=1", "/Zs", "a.c", "/I", "inc", "/diagnostics:column"],
            ),
            expect_equal(
                "clang-cl replays with /Zs and keeps its flags",
                _rewrite(["clang-cl.exe", "-c", "a.c", "/Foa.obj", "/std:c++17", "-m64"], "a.c", _CLANG_CL).argv,
                ["clang-cl.exe", "/Zs", "a.c", "/std:c++17", "-m64", "/diagnostics:column"],
            ),
            expect_equal(
                "GNU drivers never get MSVC flags",
                "/diagnostics:column" in _rewrite([_CLANG, "-c", "a.c"]).argv,
                False,
            ),
            expect_equal(
                "an unknown compiler gets no diagnostic flags",
                _rewrite(["cc", "-c", "a.c"], "a.c", _UNKNOWN).argv,
                ["cc", "-fsyntax-only", "a.c"],
            ),
            expect_equal(
                "clang-cl drops dependency-file flags",
                _rewrite(["clang-cl.exe", "/nologo", "-MF", "a.d", "-MQ", "a.obj", "/clang:-MT", "/clang:a.obj", "/clang:-MD", "-MMD", "/c", "a.c"], "a.c", _CLANG_CL).argv,
                ["clang-cl.exe", "/nologo", _CLANG_CL.syntax_only, "a.c", "/diagnostics:column"],
            ),
            expect_equal(
                "clang-cl keeps the static runtime flags",
                _rewrite(["clang-cl.exe", "-MT", "-MTd", "-MD", "/c", "a.c"], "a.c", _CLANG_CL).argv,
                ["clang-cl.exe", "-MT", "-MTd", "-MD", _CLANG_CL.syntax_only, "a.c", "/diagnostics:column"],
            ),
            expect_equal(
                "clang-tidy drops dependency-file flags for clang-cl",
                clang_tidy_argv("tidy", ["clang-cl.exe", "-MF", "a.d", "/clang:-MT", "/clang:a.obj", "-MMD", "-MT", "-c", "a.c"], "a.c", _CLANG_CL).argv,
                ["tidy", "--checks=-readability-duplicate-include,-modernize-deprecated-headers", "--header-filter=", "--use-color=false", "a.c", "--", "--driver-mode=cl", "--target=x86_64-pc-windows-msvc", "-MT"],
            ),
            expect_equal(
                "clang-tidy keeps configured disabled checks and adds the dangling-name checks for MSVC",
                clang_tidy_argv("tidy", ["cl.exe", "/c", "a.c"], "a.c", _CL, "", {}, "", ["bugprone-x", "readability-duplicate-include"]).argv,
                ["tidy", "--checks=-bugprone-x,-readability-duplicate-include,-modernize-deprecated-headers", "--header-filter=", "--use-color=false", "a.c", "--", "--driver-mode=cl", "--target=x86_64-pc-windows-msvc"],
            ),
            expect_equal(
                "MSVC with two /c is rejected",
                _rewrite(["cl.exe", "/c", "/c", "a.c"], "a.c", _CL).error != "",
                True,
            ),
            expect_equal(
                "MSVC with a missing source is rejected",
                _rewrite(["cl.exe", "/c", "b.c"], "a.c", _CL).error != "",
                True,
            ),
            expect_equal(
                "MSVC copts response files are rejected",
                _rewrite(["cl.exe", "@a.rsp", "/c", "a.c"], "a.c", _CL).error,
                "response files in copts are not supported (found @a.rsp)",
            ),
            expect_equal(
                "clang-tidy projects cl.exe into clang-cl mode",
                clang_tidy_argv("tidy", ["cl.exe", "/nologo", "/DX=1", "/c", "a.c", "/Foa.obj", "/Fdv.pdb", "/showIncludes", "/sourceDependencies", "a.json", "/I", "inc"], "a.c", _CL).argv,
                ["tidy", "--checks=-readability-duplicate-include,-modernize-deprecated-headers", "--header-filter=", "--use-color=false", "a.c", "--", "--driver-mode=cl", "--target=x86_64-pc-windows-msvc", "/nologo", "/DX=1", "/I", "inc"],
            ),
            expect_equal(
                "clang-tidy maps cl.exe /Wall to /W4 instead of clang-cl -Weverything",
                clang_tidy_argv("tidy", ["cl.exe", "/W4", "/Wall", "-Wall", "/std:c++17", "/c", "a.cc"], "a.cc", _CL).argv,
                ["tidy", "--checks=-readability-duplicate-include,-modernize-deprecated-headers", "--header-filter=", "--use-color=false", "a.cc", "--", "--driver-mode=cl", "--target=x86_64-pc-windows-msvc", "/W4", "/W4", "/W4", "/std:c++17"],
            ),
            expect_equal(
                "a C header without declarations is fine for every compiler",
                [header_language_flags("c", identity) for identity in [_LLVM, _CLANG_CL, _CL]],
                [["-xc-header"], ["/TC", "/clang:-Wno-empty-translation-unit"], ["/TC", "/wd4206"]],
            ),
            expect_equal(
                "clang-tidy gets the clang name of the cl.exe flag that accepts an empty translation unit",
                clang_tidy_argv("tidy", ["cl.exe", "/TC", "/wd4206", "/c", "a.h"], "a.h", _CL).argv,
                ["tidy", "--checks=-readability-duplicate-include,-modernize-deprecated-headers", "--header-filter=", "--use-color=false", "a.h", "--", "--driver-mode=cl", "--target=x86_64-pc-windows-msvc", "/TC", "/clang:-Wno-empty-translation-unit"],
            ),
            expect_equal(
                "clang-tidy drops the cl.exe-only /external:anglebrackets that clang-cl rejects",
                clang_tidy_argv("tidy", ["cl.exe", "/external:W0", "/external:anglebrackets", "/external:env:INCLUDE", "/c", "a.cc"], "a.cc", _CL).argv,
                ["tidy", "--checks=-readability-duplicate-include,-modernize-deprecated-headers", "--header-filter=", "--use-color=false", "a.cc", "--", "--driver-mode=cl", "--target=x86_64-pc-windows-msvc", "/external:W0", "/external:env:INCLUDE"],
            ),
            expect_equal(
                "clang-tidy keeps clang-cl /Wall",
                clang_tidy_argv("tidy", ["clang-cl.exe", "/Wall", "/c", "a.cc"], "a.cc", _CLANG_CL).argv,
                ["tidy", "--checks=-readability-duplicate-include,-modernize-deprecated-headers", "--header-filter=", "--use-color=false", "a.cc", "--", "--driver-mode=cl", "--target=x86_64-pc-windows-msvc", "/Wall"],
            ),
            expect_equal(
                "clang-tidy turns the action INCLUDE into /imsvc for MSVC",
                clang_tidy_argv("tidy", ["cl.exe", "/c", "a.c"], "a.c", _CL, "", {"INCLUDE": "C:\\crt\\include;C:\\sdk\\ucrt;", "EXTERNAL_INCLUDE": "D:\\ext"}).argv,
                ["tidy", "--checks=-readability-duplicate-include,-modernize-deprecated-headers", "--header-filter=", "--use-color=false", "a.c", "--", "--driver-mode=cl", "--target=x86_64-pc-windows-msvc", "/imsvcC:/crt/include", "/imsvcC:/sdk/ucrt", "/imsvcD:/ext", "/X"],
            ),
            expect_equal(
                "clang-tidy keeps argv /imsvc over the action INCLUDE",
                clang_tidy_argv("tidy", ["cl.exe", "/imsvcx", "/c", "a.c"], "a.c", _CL, "", {"INCLUDE": "C:\\crt"}).argv,
                ["tidy", "--checks=-readability-duplicate-include,-modernize-deprecated-headers", "--header-filter=", "--use-color=false", "a.c", "--", "--driver-mode=cl", "--target=x86_64-pc-windows-msvc", "/imsvcx"],
            ),
            expect_equal(
                "clang-tidy projects clang-cl and keeps its flags in order",
                clang_tidy_argv("tidy", ["clang-cl.exe", "-c", "a.c", "/Foa.obj", "/std:c++17", "-m64"], "a.c", _CLANG_CL, "q/.clang-tidy").argv,
                ["tidy", "--config-file=q/.clang-tidy", "--checks=-readability-duplicate-include,-modernize-deprecated-headers", "--header-filter=", "--use-color=false", "a.c", "--", "--driver-mode=cl", "--target=x86_64-pc-windows-msvc", "/std:c++17", "-m64"],
            ),
            expect_equal(
                "CUDA: include dirs the execroot lacks are dropped",
                cuda_include_dirs(
                    ["external/cccl/include", "bazel-out/bin/external/cccl", "bazel-out/bin/gen/include"],
                    ["external/cccl/include/a.h", "bazel-out/bin/gen/include/b.h"],
                ),
                ["external/cccl/include", "bazel-out/bin/gen/include"],
            ),
            expect_equal(
                "clang-tidy names precompiled headers for MSVC",
                clang_tidy_argv("tidy", ["cl.exe", "/Yuh.h", "/c", "a.c"], "a.c", _CL).error,
                "clang-tidy does not support precompiled headers (flag /Yuh.h)",
            ),
            expect_equal(
                "clang-tidy names a CUDA MSVC host compiler flag",
                cuda_tidy_argv("tidy", ["external/cuda/bin/nvcc", "-Xcompiler", "/MD", "-c", "a.cu"], "a.cu").unsupported,
                "clang-tidy does not support nvcc with an MSVC host compiler (flag /MD)",
            ),
            expect_equal(
                "clang-tidy names a CUDA cl.exe host compiler",
                cuda_tidy_argv("tidy", ["external/cuda/bin/nvcc", "-ccbin", "C:\\vs\\cl.exe", "-c", "a.cu"], "a.cu").unsupported,
                "clang-tidy does not support nvcc with an MSVC host compiler (flag -ccbin C:\\vs\\cl.exe)",
            ),
            expect_equal(
                "clang-tidy accepts nvcc.exe with backslash paths",
                "--cuda-path=C:/cuda" in cuda_tidy_argv("tidy", ["C:\\cuda\\bin\\nvcc.exe", "-c", "a.cu"], "a.cu").argv,
                True,
            ),
            expect_equal(
                "the source is the argument after /c",
                clang_syntax_source(["cl.exe", "/DX", "/c", "a.c", "/Foa.obj"]),
                "a.c",
            ),
            expect_equal(
                "a command line without -c is rejected",
                _rewrite([_CLANG, "a.c"]).error != "",
                True,
            ),
            expect_equal(
                "a command line that omits its source is rejected",
                _rewrite([_CLANG, "-c", "b.c"]).error != "",
                True,
            ),
            expect_equal(
                "an empty command line is rejected",
                _rewrite([]).error != "",
                True,
            ),
            expect_equal(
                "the source is the argument after -c",
                clang_syntax_source([_CLANG, "-DX", "-c", "a.c", "-o", "a.o"]),
                "a.c",
            ),
            expect_equal(
                "a header-parsing action names its header as the source",
                clang_syntax_source([_CLANG, "-DX", "-iquote", ".", "-xc++-header", "-fsyntax-only", "pkg/a.h"]),
                "pkg/a.h",
            ),
            expect_equal(
                "inl and ipp headers are named as the source",
                [clang_syntax_source([_CLANG, "-xc++-header", "-fsyntax-only", "pkg/a." + e]) for e in ["inl", "ipp"]],
                ["pkg/a.inl", "pkg/a.ipp"],
            ),
            expect_equal(
                "a header-parsing action is replayed without a -c",
                _rewrite([_CLANG, "-iquote", ".", "-xc++-header", "-fsyntax-only", "pkg/a.h"], "pkg/a.h").error,
                "",
            ),
            expect_equal(
                "no -c names no source",
                clang_syntax_source([_CLANG, "a.c"]),
                "",
            ),
        ],
        **kwargs,
    )

def _tidy_skips_assembly_impl(ctx):
    """Checks that clang-tidy runs on the C source of a library and not on its assembly source."""
    env = analysistest.begin(ctx)
    tidied = sorted([
        arg.rpartition("/")[2]
        for action in analysistest.target_under_test(env).actions
        if action.mnemonic == "ClangTidy"
        for arg in action.argv
        if arg.endswith(".c") or arg.endswith(".S")
    ])
    asserts.equals(env, ["answer.c"], tidied)
    return analysistest.end(env)

_tidy_skips_assembly_test = analysistest.make(
    _tidy_skips_assembly_impl,
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

def clang_syntax_analysis_tests(name, **kwargs):
    """Instantiates the syntax aspect analysis tests."""
    write_file(
        name = name + "_c",
        out = name + "/answer.c",
        content = ["int answer(void) { return 42; }", ""],
    )
    write_file(
        name = name + "_s",
        out = name + "/stub.S",
        content = [""],
    )
    cc_library(
        name = name + "_mixed",
        srcs = [name + "_c", name + "_s"],
        tags = ["manual"],
    )
    _tidy_skips_assembly_test(
        name = name,
        target_under_test = name + "_mixed",
        **kwargs,
    )
