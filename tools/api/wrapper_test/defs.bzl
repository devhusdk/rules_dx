"""Checks that every language's wrappers keep what their upstream rules give: data runfiles and providers."""

load("@aspect_rules_js//js:providers.bzl", "JsInfo")
load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_cc//cc/common:cc_shared_library_info.bzl", "CcSharedLibraryInfo")
load("@rules_cc//cc/common:debug_package_info.bzl", "DebugPackageInfo")
load("@rules_dart//dart:providers.bzl", "DartRecordedUsesInfo")
load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetAssemblyCompileInfo", "DotnetAssemblyRuntimeInfo", "DotnetBinaryInfo", "StaticWebAssetsInfo")
load("@rules_go//go:def.bzl", "GoArchive", "GoInfo")
load("@rules_haskell//haskell:providers.bzl", "HaskellInfo")
load("@rules_java//java/common:java_common.bzl", "java_common")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("@rules_java//java/common:proguard_spec_info.bzl", "ProguardSpecInfo")
load("@rules_kotlin//kotlin/internal:defs.bzl", "KtJvmInfo")
load("@rules_perl//perl:defs.bzl", "PerlInfo")
load("@rules_powershell//powershell:defs.bzl", "PwshInfo")
load("@rules_py//py:defs.bzl", "PyInfo", "PyWheelsInfo")
load("@rules_py//py/private:import_dirs_info.bzl", "ImportDirsInfo")
load("@rules_py//py/private:pyc.bzl", "PycInfo")
load("@rules_ruby//ruby/private:providers.bzl", "RubyFilesInfo")
load("@rules_rust//rust:defs.bzl", "rust_common")
load("@rules_rust//rust/private:providers.bzl", "AllocatorLibrariesImplInfo")
load("@rules_scala//scala:jars_to_labels.bzl", "JarsToLabelsInfo")
load("@rules_scala//scala:providers.bzl", "ScalaInfo")
load("@rules_swift//swift:providers.bzl", "SwiftInfo")
load("//cc:defs.bzl", "cc_binary", "cc_library", "cc_test")
load("//core:defs.bzl", "shell_binary", "shell_test")
load("//csharp:defs.bzl", "csharp_binary", "csharp_library", "csharp_test")
load("//d:defs.bzl", "d_binary", "d_test")
load("//dart:defs.bzl", "dart_binary", "dart_library", "dart_test")
load("//elixir:defs.bzl", "elixir_app", "elixir_binary", "elixir_test")
load("//erlang:defs.bzl", "erlang_app", "erlang_binary", "erlang_ct_test", "erlang_nif", "erlang_test")
load("//fortran:defs.bzl", "fortran_binary", "fortran_library", "fortran_test")
load("//fsharp:defs.bzl", "fsharp_binary", "fsharp_library", "fsharp_test")
load("//go:defs.bzl", "go_binary", "go_library", "go_test")
load("//haskell:defs.bzl", "haskell_binary", "haskell_library", "haskell_test")
load("//java:defs.bzl", "java_binary", "java_library", "java_test")
load("//java:grpc.bzl", "java_grpc_library")
load("//java:proto.bzl", "java_proto_library")
load("//javascript:defs.bzl", "javascript_binary", "javascript_library", "javascript_test")
load("//julia:defs.bzl", "julia_binary", "julia_library", "julia_test")
load("//kotlin:defs.bzl", "kotlin_binary", "kotlin_library", "kotlin_test")
load("//lua:defs.bzl", "lua_binary", "lua_library", "lua_test")
load("//ocaml:defs.bzl", "ocaml_binary", "ocaml_dune_library", "ocaml_module")
load("//perl:defs.bzl", "perl_binary", "perl_library", "perl_test")
load("//php:defs.bzl", "php_binary", "php_library", "php_test")
load("//powershell:defs.bzl", "powershell_binary", "powershell_library", "powershell_test")
load("//protobuf:defs.bzl", "protobuf_library")
load("//python:defs.bzl", "python_binary", "python_library", "python_test")
load("//ruby:defs.bzl", "ruby_binary", "ruby_library", "ruby_test")
load("//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("//scala:defs.bzl", "scala_binary", "scala_library", "scala_test")
load("//swift:defs.bzl", "swift_binary", "swift_library", "swift_test")
load("//zig:defs.bzl", "zig_binary", "zig_library", "zig_test")

visibility("private")

_HIDDEN = ".hidden_runfile"

def _carrier_impl(ctx):
    shown = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(shown, "{}\n")
    hidden = ctx.actions.declare_file(ctx.label.name + _HIDDEN)
    ctx.actions.write(hidden, "")
    return [DefaultInfo(files = depset([shown]), runfiles = ctx.runfiles(files = [hidden]))]

_carrier = rule(implementation = _carrier_impl)

def _data_runfiles_impl(ctx):
    env = analysistest.begin(ctx)
    lost = [
        target.label.name
        for target in ctx.attr.subjects
        if not [f for f in target[DefaultInfo].default_runfiles.files.to_list() if f.basename.endswith(_HIDDEN)]
    ]
    asserts.equals(env, [], lost)
    return analysistest.end(env)

_data_runfiles_test = analysistest.make(
    _data_runfiles_impl,
    attrs = {"subjects": attr.label_list()},
)

_PROVIDERS = {
    "AllocatorLibrariesImplInfo": AllocatorLibrariesImplInfo,
    "CcInfo": CcInfo,
    "CcSharedLibraryInfo": CcSharedLibraryInfo,
    "CrateInfo": rust_common.crate_info,
    "DartRecordedUsesInfo": DartRecordedUsesInfo,
    "DebugPackageInfo": DebugPackageInfo,
    "DepInfo": rust_common.dep_info,
    "DotnetAssemblyCompileInfo": DotnetAssemblyCompileInfo,
    "DotnetAssemblyRuntimeInfo": DotnetAssemblyRuntimeInfo,
    "DotnetBinaryInfo": DotnetBinaryInfo,
    "GoArchive": GoArchive,
    "GoInfo": GoInfo,
    "HaskellInfo": HaskellInfo,
    "ImportDirsInfo": ImportDirsInfo,
    "JarsToLabelsInfo": JarsToLabelsInfo,
    "JavaInfo": JavaInfo,
    "JavaRuntimeClasspathInfo": java_common.JavaRuntimeClasspathInfo,
    "JsInfo": JsInfo,
    "KtJvmInfo": KtJvmInfo,
    "PerlInfo": PerlInfo,
    "ProguardSpecInfo": ProguardSpecInfo,
    "PwshInfo": PwshInfo,
    "PyInfo": PyInfo,
    "PyWheelsInfo": PyWheelsInfo,
    "PycInfo": PycInfo,
    "RubyFilesInfo": RubyFilesInfo,
    "ScalaInfo": ScalaInfo,
    "StaticWebAssetsInfo": StaticWebAssetsInfo,
    "SwiftInfo": SwiftInfo,
}

def _providers_impl(ctx):
    env = analysistest.begin(ctx)
    lost = [
        "%s: %s" % (subject.label.name, name)
        for subject, upstream in zip(ctx.attr.subjects, ctx.attr.upstreams)
        for name, provider in _PROVIDERS.items()
        if provider in upstream and provider not in subject
    ]
    asserts.equals(env, [], lost)
    return analysistest.end(env)

_providers_test = analysistest.make(
    _providers_impl,
    attrs = {"subjects": attr.label_list(), "upstreams": attr.label_list()},
)

_MAIN = {"main_class": "p.Main"}

_TEST_CLASS = {"test_class": "p.ATest"}

_LANGUAGES = {
    "cc": struct(binary = cc_binary, test = cc_test, library = cc_library, ext = "cc"),
    "csharp": struct(binary = csharp_binary, test = csharp_test, library = csharp_library, ext = "cs"),
    "d": struct(binary = d_binary, test = d_test, ext = "d"),
    "dart": struct(binary = dart_binary, test = dart_test, library = dart_library, ext = "dart", library_src = "lib/{}.dart"),
    "fortran": struct(binary = fortran_binary, test = fortran_test, library = fortran_library, ext = "f90"),
    "fsharp": struct(binary = fsharp_binary, test = fsharp_test, library = fsharp_library, ext = "fs"),
    "go": struct(binary = go_binary, test = go_test, library = go_library, ext = "go", library_attrs = {"importpath": "example.com/data"}),
    "haskell": struct(binary = haskell_binary, test = haskell_test, library = haskell_library, ext = "hs", library_src = "DataLibrary.hs"),
    "java": struct(binary = java_binary, test = java_test, library = java_library, ext = "java", binary_attrs = _MAIN, test_attrs = _TEST_CLASS),
    "javascript": struct(binary = javascript_binary, test = javascript_test, library = javascript_library, ext = "js", deps = "data"),
    "julia": struct(binary = julia_binary, test = julia_test, library = julia_library, ext = "jl"),
    "kotlin": struct(binary = kotlin_binary, test = kotlin_test, library = kotlin_library, ext = "kt", binary_attrs = _MAIN, test_attrs = _TEST_CLASS),
    "lua": struct(binary = lua_binary, test = lua_test, library = lua_library, ext = "lua"),
    "ocaml": struct(binary = ocaml_binary, ext = "ml", takes_main = True),
    "perl": struct(binary = perl_binary, test = perl_test, library = perl_library, ext = "pl", library_src = "{}.pm"),
    "php": struct(binary = php_binary, test = php_test, library = php_library, ext = "php"),
    "powershell": struct(binary = powershell_binary, test = powershell_test, library = powershell_library, ext = "ps1", library_src = "{}.psm1"),
    "python": struct(binary = python_binary, test = python_test, library = python_library, ext = "py"),
    "ruby": struct(binary = ruby_binary, test = ruby_test, library = ruby_library, ext = "rb"),
    "rust": struct(binary = rust_binary, test = rust_test, library = rust_library, ext = "rs"),
    "scala": struct(binary = scala_binary, test = scala_test, library = scala_library, ext = "scala", binary_attrs = _MAIN),
    "shell": struct(binary = shell_binary, test = shell_test, ext = "sh"),
    "swift": struct(binary = swift_binary, test = swift_test, library = swift_library, ext = "swift"),
    "zig": struct(binary = zig_binary, test = zig_test, library = zig_library, ext = "zig"),
}

def _source(name):
    write_file(name = name.replace("/", "_") + "_source", out = name, content = [""], testonly = True)
    return name

def _subjects():
    data = [":carrier"]
    subjects = []
    libraries = []
    for language, spec in _LANGUAGES.items():
        kinds = [(kind, getattr(spec, kind)) for kind in ["binary", "test"] if hasattr(spec, kind)]
        library = language + "_data_library"
        if hasattr(spec, "library"):
            src = getattr(spec, "library_src", "{}." + spec.ext).format(library)
            spec.library(name = library, srcs = [_source(src)], data = data, testonly = True, tags = ["manual"], **getattr(spec, "library_attrs", {}))
            libraries.append(":" + library)
        for kind, macro in kinds:
            attrs = dict(getattr(spec, kind + "_attrs", {}), testonly = True, tags = ["manual"])
            direct = language + "_direct_" + kind
            src = _source(direct + "." + spec.ext)
            main = {"main": src} if getattr(spec, "takes_main", False) else {}
            macro(name = direct, srcs = [src], data = data, **(attrs | main))
            subjects.append(":" + direct)
            if hasattr(spec, "library"):
                through = language + "_through_library_" + kind
                attrs[getattr(spec, "deps", "deps")] = [":" + library]
                macro(name = through, srcs = [_source(through + "." + spec.ext)], **attrs)
                subjects.append(":" + through)
    return struct(programs = subjects, libraries = libraries)

def _erlang_and_elixir_subjects():
    data = [":carrier"]
    attrs = {"testonly": True, "tags": ["manual"]}
    erlang_app(name = "erlang_data_app", app_name = "erlang_data_app", srcs = [_source("erlang_data_app.erl")], **attrs)
    erlang_binary(name = "erlang_direct_binary", app = ":erlang_data_app", data = data, **attrs)
    erlang_test(name = "erlang_direct_test", app = ":erlang_data_app", srcs = [_source("erlang_data_tests.erl")], data = data, **attrs)
    erlang_ct_test(name = "erlang_direct_ct_test", app = ":erlang_data_app", srcs = [_source("erlang_data_SUITE.erl")], data = data, **attrs)
    elixir_app(name = "elixir_data_app", app_name = "elixir_data_app", srcs = [_source("elixir_data_app.ex")], **attrs)
    elixir_binary(name = "elixir_direct_binary", app = ":elixir_data_app", data = data, **attrs)
    elixir_test(name = "elixir_direct_test", deps = [":elixir_data_app"], srcs = [_source("elixir_data_test.exs")], data = data, **attrs)
    return struct(
        programs = [
            ":erlang_direct_binary",
            ":erlang_direct_test",
            ":erlang_direct_ct_test",
            ":elixir_direct_binary",
            ":elixir_direct_test",
        ],
        wrapped = [
            ":erlang_data_app",
            ":erlang_direct_test",
            ":erlang_direct_ct_test",
            ":elixir_data_app",
            ":elixir_direct_test",
        ],
    )

def _ocaml_dependency_subjects():
    data = [":carrier"]
    attrs = {"testonly": True, "tags": ["manual"]}
    cc_library(name = "ocaml_data_cc", srcs = [_source("ocaml_data_cc.c")], data = data, **attrs)
    ocaml_module(name = "ocaml_data_module", src = _source("ocaml_data_module.ml"), data = data, **attrs)
    ocaml_dune_library(
        name = "ocaml_data_dune",
        srcs = [_source("dune-project")],
        dune = "//ocaml:dune",
        libraries = ["data"],
        package = "data",
        workspace = "dune-project",
        deps = [":ocaml_data_module"],
        **attrs,
    )
    programs = []
    for name, cc_deps, deps in [
        ("cc", [":ocaml_data_cc"], []),
        ("dune", [], [":ocaml_data_dune"]),
    ]:
        binary = "ocaml_through_%s_binary" % name
        source = _source(binary + ".ml")
        ocaml_binary(name = binary, srcs = [source], main = source, cc_deps = cc_deps, deps = deps, **attrs)
        programs.append(":" + binary)
    return programs

def _binary_output_subjects():
    attrs = {"testonly": True, "tags": ["manual"]}
    go_binary(name = "go_c_archive_binary", srcs = [_source("go_c_archive_binary.go")], cgo = True, linkmode = "c-archive", **attrs)
    go_binary(name = "go_c_shared_binary", srcs = [_source("go_c_shared_binary.go")], cgo = True, linkmode = "c-shared", **attrs)
    dart_binary(name = "dart_recording_binary", srcs = [_source("dart_recording_binary.dart")], record_use = True, **attrs)
    return [":go_c_archive_binary", ":go_c_shared_binary", ":dart_recording_binary"]

def _java_grpc_subjects():
    attrs = {"testonly": True, "tags": ["manual"]}
    java_library(name = "grpc_data_library", srcs = [_source("grpc_data_library.java")], data = [":carrier"], **attrs)
    protobuf_library(name = "grpc_data_proto", srcs = [_source("grpc_data.proto")], **attrs)
    java_proto_library(name = "grpc_data_java_proto", proto = ":grpc_data_proto", **attrs)
    java_grpc_library(name = "grpc_data_java_grpc", proto = ":grpc_data_proto", java_proto = ":grpc_data_java_proto", grpc = [":grpc_data_library"], **attrs)
    return [":grpc_data_java_grpc"]

def _erlang_native_subjects():
    attrs = {"testonly": True, "tags": ["manual"]}
    erlang_nif(name = "erlang_data_nif", srcs = [_source("erlang_data_nif.c")], data = [":carrier"], **attrs)
    erlang_app(name = "erlang_priv_app", app_name = "erlang_priv_app", srcs = [_source("erlang_priv_app.erl")], priv = [":carrier"], **attrs)
    elixir_app(name = "elixir_priv_app", app_name = "elixir_priv_app", srcs = [_source("elixir_priv_app.ex")], priv = [":carrier"], **attrs)
    return [":erlang_data_nif", ":erlang_priv_app", ":elixir_priv_app"]

def wrapper_tests(data_runfiles_name, providers_name, **kwargs):
    """Declares a library, a binary and a test of each language, and the tests that their wrappers keep data runfiles and providers."""
    _carrier(name = "carrier", testonly = True)
    subjects = _subjects()
    beam = _erlang_and_elixir_subjects()
    ocaml = _ocaml_dependency_subjects()
    wrapped = subjects.libraries + subjects.programs + beam.wrapped + _binary_output_subjects()
    linux_only = select({
        "@platforms//os:linux": [],
        "//conditions:default": ["@platforms//os:none"],
    })
    _data_runfiles_test(
        name = data_runfiles_name,
        subjects = subjects.programs + beam.programs + ocaml + _java_grpc_subjects() + _erlang_native_subjects(),
        target_under_test = ":carrier",
        target_compatible_with = linux_only,
        **kwargs,
    )
    _providers_test(
        name = providers_name,
        subjects = wrapped,
        upstreams = [subject + "_upstream" for subject in wrapped],
        target_under_test = ":carrier",
        target_compatible_with = linux_only,
        **kwargs,
    )
