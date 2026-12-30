"""Fortran toolchain that links Fortran code against flang-rt built by the C++ toolchain."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_fortran//fortran/private:providers.bzl", "FortranToolchainInfo")
load("//core:platform_key.bzl", "macos_os_attr", "target_is_macos", "target_is_windows", "windows_os_attr")
load("//core/quality:fortran_flags.bzl", "MODULE_FLAG_FORMAT")

visibility("public")

PREPROCESSOR_FLAG = "-cpp"

def toolchain_fields(compiler, archiver, all_files, runtime_ccinfo, compiler_flags = []):
    """Returns the FortranToolchainInfo fields; the compiler doubles as the unused linker."""
    return {
        "all_files": all_files,
        "archiver": archiver,
        "compiler": compiler,
        "compiler_flags": compiler_flags,
        "linker": compiler,
        "linker_flags": [],
        "module_flag_format": MODULE_FLAG_FORMAT,
        "preprocessor_flag": PREPROCESSOR_FLAG,
        "preprocessor_flags": [],
        "runtime_ccinfo": runtime_ccinfo,
        "runtime_libraries": [],
    }

def deployment_flags(minimum_os):
    """Returns the Flang flags that pin Mach-O objects to the macOS deployment target the C++ link uses."""
    return ["-mmacos-version-min=" + minimum_os]

def msvc_runtime_flags(features, compilation_mode):
    """Returns the Flang flags that name the same MSVC CRT in each object as the C++ link uses."""
    linkage = "static" if "static_link_msvcrt" in features else "dll"
    return ["-fms-runtime-lib=" + linkage + ("_dbg" if compilation_mode == "dbg" else "")]

def target_flags(triple, modules_dir):
    """Returns the Flang flags that compile for a target; Flang looks up a nested intrinsic module by the path it found, so "." is an intrinsic directory too."""
    return ["--target=" + triple, "-fintrinsic-modules-path", modules_dir, "-fintrinsic-modules-path", "."]

def bitcode_compiler_flags(triple):
    """Returns the Clang flags that add libFuzzer's coverage to the bitcode of a fuzz build."""
    return ["--target=" + triple, "-O1", "-fsanitize-coverage=inline-8bit-counters,pc-table,trace-cmp"]

def _dx_fortran_toolchain_impl(ctx):
    compiler = ctx.executable.compiler
    archiver = ctx.executable.archiver
    modules = ctx.files.intrinsic_modules
    all_files = depset([compiler, archiver] + modules)
    flags = target_flags(ctx.attr.target_triple[0], modules[0].dirname)
    if target_is_macos(ctx):
        xcode_config = ctx.attr._xcode_config[apple_common.XcodeVersionConfig]
        flags += deployment_flags(str(xcode_config.minimum_os_for_platform_type(apple_common.platform_type.macos)))
    if target_is_windows(ctx):
        flags += msvc_runtime_flags(ctx.features, ctx.var["COMPILATION_MODE"])
    fields = toolchain_fields(compiler, archiver, all_files, ctx.attr.runtime[CcInfo], flags)
    if target_is_windows(ctx) and ctx.attr.fuzzing:
        # Why: lld-link cannot run the sancov pass at link time, as the other linkers do.
        fields["bitcode_compiler"] = ctx.executable.bitcode_compiler
        fields["bitcode_compiler_flags"] = bitcode_compiler_flags(ctx.attr.target_triple[0])
    info = FortranToolchainInfo(**fields)
    return [platform_common.ToolchainInfo(fortran = info), info]

dx_fortran_toolchain = rule(
    implementation = _dx_fortran_toolchain_impl,
    doc = "Declares Flang as the rules_fortran compiler with flang-rt as the runtime.",
    attrs = {
        "archiver": attr.label(mandatory = True, allow_single_file = True, executable = True, cfg = "exec", doc = "llvm-ar."),
        "bitcode_compiler": attr.label(mandatory = True, allow_single_file = True, executable = True, cfg = "exec", doc = "Clang, which instruments the bitcode of a Windows fuzz build."),
        "compiler": attr.label(mandatory = True, allow_single_file = True, executable = True, cfg = "exec", doc = "The Flang driver."),
        "fuzzing": attr.bool(doc = "Whether this is a libFuzzer build."),
        "intrinsic_modules": attr.label(mandatory = True, allow_files = [".mod"], doc = "The target's intrinsic modules, all in one directory."),
        "runtime": attr.label(mandatory = True, providers = [CcInfo], doc = "The flang-rt cc_library."),
        "target_triple": attr.string_list(mandatory = True, doc = "The one LLVM triple that Flang compiles for."),
        "_macos": macos_os_attr(),
        "_windows_os": windows_os_attr(),
        "_xcode_config": attr.label(default = configuration_field(fragment = "apple", name = "xcode_config_label")),
    },
    fragments = ["apple"],
)
