"""Checks where the public macros of every language put min_os, platforms, deprecation and target_compatible_with."""

load("//android:defs.bzl", "android_apk_set", "android_resources")
load("//ansible:defs.bzl", "ansible_library")
load("//api_spec:defs.bzl", "api_spec_library")
load("//appimage:defs.bzl", "appimage_package")
load("//apple:defs.bzl", "apple_ios_app_test")
load("//asciidoc:defs.bzl", "asciidoc_library")
load("//astro:defs.bzl", "astro_build", "astro_library", "astro_test")
load("//avro:defs.bzl", "avro_library")
load("//bicep:defs.bzl", "bicep_library")
load("//capnproto:defs.bzl", "capnproto_library")
load("//capnproto:rust.bzl", "capnproto_rust_library")
load("//cc:defs.bzl", "cc_bench", "cc_binary", "cc_fuzz_test", "cc_library", "cc_objc_library", "cc_shared_library", "cc_test")
load("//cc:grpc.bzl", "cc_grpc_library")
load("//cc:proto.bzl", "cc_proto_library")
load("//cloudformation:defs.bzl", "cloudformation_library")
load("//cmake:defs.bzl", "cmake_library")
load("//core/testing:defs.bzl", "expect_equal", "expect_false", "starlark_test")
load("//csharp:defs.bzl", "csharp_bench", "csharp_binary", "csharp_fuzz_test", "csharp_library", "csharp_test")
load("//csharp:proto.bzl", "csharp_proto_library")
load("//cuda:defs.bzl", "cuda_bench", "cuda_binary", "cuda_library", "cuda_objects", "cuda_test")
load("//d:defs.bzl", "d_bench", "d_binary", "d_fuzz_test", "d_library", "d_test")
load("//dart:defs.bzl", "dart_bench", "dart_binary", "dart_fuzz_test", "dart_library", "dart_test")
load("//dockerfile:defs.bzl", "dockerfile_library")
load("//elixir:defs.bzl", "elixir_app", "elixir_bench", "elixir_escript_archive", "elixir_fuzz_test", "elixir_library", "elixir_test")
load("//erlang:defs.bzl", "erlang_app", "erlang_bench", "erlang_ct_test", "erlang_escript_archive", "erlang_fuzz_test", "erlang_nif", "erlang_test")
load("//flatbuffers:defs.bzl", "flatbuffers_conform_test", "flatbuffers_library")
load("//flatbuffers:rust.bzl", "flatbuffers_rust_library")
load("//flutter:defs.bzl", "flutter_android_app", "flutter_app", "flutter_bench", "flutter_ios_app", "flutter_library", "flutter_test", "flutter_web_app", "flutter_web_bundle")
load("//fortran:defs.bzl", "fortran_bench", "fortran_binary", "fortran_fuzz_test", "fortran_library", "fortran_test")
load("//fsharp:defs.bzl", "fsharp_bench", "fsharp_binary", "fsharp_fuzz_test", "fsharp_library", "fsharp_test")
load("//go:defs.bzl", "go_bench", "go_binary", "go_fuzz_test", "go_library", "go_test")
load("//go:proto.bzl", "go_proto_library")
load("//haskell:defs.bzl", "haskell_bench", "haskell_binary", "haskell_cabal_paths", "haskell_library", "haskell_test")
load("//helm:defs.bzl", "helm_library")
load("//java:defs.bzl", "java_bench", "java_binary", "java_fuzz_test", "java_library", "java_test")
load("//java:grpc.bzl", "java_grpc_library")
load("//java:proto.bzl", "java_proto_library")
load("//javascript:defs.bzl", "deno_library", "deno_test", "javascript_bench", "javascript_binary", "javascript_extension", "javascript_fuzz_test", "javascript_library", "javascript_manifest", "javascript_next_app", "javascript_test", "javascript_vite_build", "javascript_wasm_bindgen_library", "javascript_web_app", "javascript_web_bundle", "javascript_web_server")
load("//julia:defs.bzl", "julia_bench", "julia_binary", "julia_library", "julia_package_test", "julia_standalone_binary", "julia_test")
load("//kotlin:defs.bzl", "kotlin_bench", "kotlin_binary", "kotlin_fuzz_test", "kotlin_library", "kotlin_test")
load("//kotlin:proto.bzl", "kotlin_proto_library")
load("//kubernetes:defs.bzl", "kubernetes_library")
load("//lua:defs.bzl", "lua_bench", "lua_binary", "lua_fuzz_test", "lua_library", "lua_test")
load("//make:defs.bzl", "make_library")
load("//mdx:defs.bzl", "mdx_build", "mdx_library", "mdx_test")
load("//msix:defs.bzl", "msix_package", "msix_sign")
load("//ocaml:defs.bzl", "ocaml_bench", "ocaml_binary", "ocaml_dune_library", "ocaml_fuzz_test", "ocaml_library", "ocaml_module", "ocaml_ppx", "ocaml_signature", "ocaml_test")
load("//perl:defs.bzl", "perl_bench", "perl_binary", "perl_library", "perl_test")
load("//php:defs.bzl", "php_bench", "php_binary", "php_fuzz_test", "php_library", "php_test")
load("//powershell:defs.bzl", "powershell_bench", "powershell_binary", "powershell_library", "powershell_source_library", "powershell_test")
load("//protobuf:defs.bzl", "protobuf_library")
load("//python:defs.bzl", "python_bench", "python_binary", "python_extension", "python_fuzz_test", "python_library", "python_metadata", "python_test")
load("//python:grpc.bzl", "python_grpc_library")
load("//python:proto.bzl", "python_proto_library")
load("//qt:defs.bzl", "qt_bundle", "qt_cc_binary", "qt_cc_library", "qt_cc_test", "qt_qml_module", "qt_rust_cc_library")
load("//qt:rust.bzl", "qt_rust_library")
load("//rego:defs.bzl", "rego_bench", "rego_library", "rego_test")
load("//rst:defs.bzl", "rst_library")
load("//ruby:defs.bzl", "ruby_bench", "ruby_binary", "ruby_fuzz_test", "ruby_library", "ruby_test")
load("//rust:defs.bzl", "rust_bench", "rust_binary", "rust_build_script", "rust_fuzz_test", "rust_library", "rust_proc_macro", "rust_shared_library", "rust_static_library", "rust_test")
load("//rust:proto.bzl", "rust_proto_library", "rust_proto_transform")
load("//rust:wasm_bindgen.bzl", "rust_wasm_bindgen_binary", "rust_wasm_bindgen_test")
load("//scala:defs.bzl", "scala_bench", "scala_binary", "scala_fuzz_test", "scala_library", "scala_test", "twirl_library")
load("//sql:defs.bzl", "sql_library")
load("//svelte:defs.bzl", "svelte_build", "svelte_library", "svelte_test")
load("//swift:defs.bzl", "swift_bench", "swift_binary", "swift_fuzz_test", "swift_library", "swift_source_library", "swift_test")
load("//terraform:defs.bzl", "terraform_library")
load("//thrift:defs.bzl", "thrift_library")
load("//thrift:rust.bzl", "thrift_rust_library")
load("//typescript:defs.bzl", "typescript_bench", "typescript_binary", "typescript_config", "typescript_fuzz_test", "typescript_library", "typescript_playwright_test", "typescript_test")
load("//vue:defs.bzl", "vue_build", "vue_library", "vue_nuxt_app", "vue_test")
load("//zig:defs.bzl", "zig_bench", "zig_binary", "zig_library", "zig_test")

visibility("private")

_MIN_OS = {"ios": "99.0"}

_PLATFORMS = ["linux_x86_64"]

_DEPRECATION = "use b"

_PUBLIC_SUFFIXES = ["", "_deploy.jar", "_ssr", "_test_app"]

# Why: os:none keeps these analysis-only stubs from being built.
_NEVER_BUILT = {
    "deprecation": _DEPRECATION,
    "tags": ["manual"],
    "target_compatible_with": ["@platforms//os:none"],
}

def _takes(macro, on = "", min_os_on = [], variants = [], **kwargs):
    """Describes a macro that takes min_os and platforms: they reach its public target, or the binary that target runs, named with the suffix on. min_os alone also reaches the private targets min_os_on, where {} stands for the name. Both also reach the variants of the public target, named with these suffixes."""
    return struct(kwargs = kwargs | {"min_os": _MIN_OS, "platforms": _PLATFORMS}, macro = macro, min_os_on = min_os_on, on = on, takes = True, variants = variants, wraps = False)

def _refuses(macro, **kwargs):
    """Describes a macro whose public rule has no min_os, so Bazel rejects it at the name of the target."""
    return struct(kwargs = kwargs, macro = macro, takes = False, wraps = False)

def _wraps(macro, **kwargs):
    """Describes a macro that passes every attribute on to one rule of its own name, which has no min_os."""
    return struct(kwargs = kwargs, macro = macro, takes = False, wraps = True)

ENTRY_MACROS = {
    "android_apk_set": _refuses(android_apk_set, aab = ":a", device_spec = "a.json"),
    "android_resources": _refuses(android_resources, custom_package = "a", manifest = "AndroidManifest.xml", resource_files = ["res/values/a.xml"]),
    "ansible_library": _wraps(ansible_library, srcs = [":a.yaml"], playbooks = [":a.yaml"]),
    "api_spec_library": _wraps(api_spec_library, srcs = [":a.yaml"], refs = [":b.yaml"]),
    "appimage_package": _refuses(appimage_package, app_name = "a", binary = ":a", desktop = "a.desktop", icon = "a.svg", notice = ["NOTICE.txt"], version = "1.0"),
    "apple_ios_app_test": _refuses(apple_ios_app_test, app = ":a", device_type = "iPhone 16", os_version = "18.5", deps = [":a_tests"]),
    "asciidoc_library": _wraps(asciidoc_library, srcs = [":a.adoc"], deps = [":b"]),
    "astro_build": _refuses(astro_build, srcs = ["a.astro"], config = "a.config.mjs", node_modules = "//:node_modules"),
    "astro_library": _takes(astro_library, srcs = ["a.astro"]),
    "astro_test": _takes(astro_test, srcs = ["a.test.js"], node_modules = "//:node_modules", package_json = "//:package_json"),
    "avro_library": _wraps(avro_library, srcs = [":a.avsc"], cc_namespace = "a"),
    "bicep_library": _wraps(bicep_library, srcs = [":a.bicep"], data = [":a.json"]),
    "capnproto_library": _wraps(capnproto_library, srcs = [":a.capnp"], deps = [":b"]),
    "capnproto_rust_library": _refuses(capnproto_rust_library, library = ":a"),
    "cc_bench": _takes(cc_bench, on = "_bin", variants = ["_bin.debug_symbols"], srcs = ["a.cc"]),
    "cc_binary": _takes(cc_binary, variants = [".debug_symbols"], srcs = ["a.cc"]),
    "cc_fuzz_test": _takes(cc_fuzz_test, on = "_bin", variants = ["_bin.debug_symbols"], srcs = ["a.cc"]),
    "cc_grpc_library": _refuses(cc_grpc_library, proto = ":a_proto", cc_proto = ":a_cc_proto"),
    "cc_library": _takes(cc_library, srcs = ["a.cc"]),
    "cc_objc_library": _refuses(cc_objc_library, srcs = ["a.m"]),
    "cc_proto_library": _refuses(cc_proto_library, proto = ":a_proto"),
    "cc_shared_library": _takes(cc_shared_library, deps = [":b"]),
    "cc_test": _takes(cc_test, srcs = ["a.cc"]),
    "cloudformation_library": _wraps(cloudformation_library, srcs = [":a.yaml"], deps = [":b"]),
    "cmake_library": _wraps(cmake_library, srcs = [":a.cmake"], deps = [":b"]),
    "csharp_bench": _takes(csharp_bench, srcs = ["A.cs"]),
    "csharp_binary": _takes(csharp_binary, srcs = ["A.cs"]),
    "csharp_fuzz_test": _takes(csharp_fuzz_test, srcs = ["A.cs"]),
    "csharp_library": _takes(csharp_library, srcs = ["A.cs"]),
    "csharp_proto_library": _takes(csharp_proto_library, proto = ":a_proto", deps = [":a"]),
    "csharp_test": _takes(csharp_test, srcs = ["A.cs"]),
    "cuda_bench": _takes(cuda_bench, on = "_bin", variants = ["_bin.debug_symbols"], srcs = ["a.cu"], gpu_archs = ["sm_89"]),
    "cuda_binary": _takes(cuda_binary, variants = [".debug_symbols"], srcs = ["a.cc"], gpu_archs = ["sm_89"]),
    "cuda_library": _takes(cuda_library, srcs = ["a.cu"], gpu_archs = ["sm_89"]),
    "cuda_objects": _takes(cuda_objects, srcs = ["a.cu"], gpu_archs = ["sm_89"]),
    "cuda_test": _takes(cuda_test, srcs = ["a.cc"], gpu_archs = ["sm_89"]),
    "d_bench": _takes(d_bench, on = "_bin", srcs = ["a.d"]),
    "d_binary": _takes(d_binary, srcs = ["a.d"]),
    "d_fuzz_test": _takes(d_fuzz_test, on = "_bin", srcs = ["a.d"]),
    "d_library": _takes(d_library, srcs = ["a.d"]),
    "d_test": _takes(d_test, srcs = ["a.d"]),
    "dart_bench": _takes(dart_bench, main = "a.dart"),
    "dart_binary": _takes(dart_binary, main = "a.dart"),
    "dart_fuzz_test": _takes(dart_fuzz_test, on = "_bin", main = "a.dart"),
    "dart_library": _takes(dart_library, srcs = ["lib/a.dart"]),
    "dart_test": _takes(dart_test, main = "a.dart"),
    "deno_library": _refuses(deno_library, srcs = ["a.ts"]),
    "deno_test": _refuses(deno_test, srcs = ["a.test.ts"]),
    "dockerfile_library": _wraps(dockerfile_library, srcs = [":Dockerfile"], deps = [":b"]),
    "elixir_app": _takes(elixir_app, srcs = ["lib/a.ex"]),
    "elixir_bench": _takes(elixir_bench, srcs = ["a.exs"]),
    "elixir_escript_archive": _takes(elixir_escript_archive, app = ":a", main_module = "A"),
    "elixir_fuzz_test": _takes(elixir_fuzz_test, main = "a.exs"),
    "elixir_library": _wraps(elixir_library, srcs = [":a.exs"], deps = [":b"]),
    "elixir_test": _takes(elixir_test, srcs = ["a.exs"]),
    "erlang_app": _takes(erlang_app, variants = ["_test_app"], srcs = ["src/a.erl"]),
    "erlang_bench": _takes(erlang_bench, app = ":a", srcs = ["test/a_SUITE.erl"]),
    "erlang_ct_test": _takes(erlang_ct_test, app = ":a", srcs = ["test/a_SUITE.erl"]),
    "erlang_escript_archive": _takes(erlang_escript_archive, app = ":a"),
    "erlang_fuzz_test": _takes(erlang_fuzz_test, main = "fuzz_a.erl"),
    "erlang_nif": _takes(erlang_nif, min_os_on = ["_{}_c", "_{}_c_min_os"], srcs = ["a.c"]),
    "erlang_test": _takes(erlang_test, app = ":a", srcs = ["test/a_tests.erl"]),
    "flatbuffers_conform_test": _refuses(flatbuffers_conform_test, baseline = ":a", library = ":b"),
    "flatbuffers_library": _wraps(flatbuffers_library, srcs = [":a.fbs"], deps = [":b"]),
    "flatbuffers_rust_library": _refuses(flatbuffers_rust_library, library = ":a"),
    "flutter_android_app": _refuses(flutter_android_app, app_id = "a.b", app = ":a"),
    "flutter_app": _takes(flutter_app, main = "lib/a.dart", package = ":a"),
    "flutter_bench": _takes(flutter_bench, main = "a.dart", package = ":a"),
    "flutter_ios_app": _refuses(flutter_ios_app, app = ":flutter_app", bundle_id = "a.b", launch_storyboard = "a.storyboard"),
    "flutter_library": _takes(flutter_library, srcs = ["lib/a.dart"], package = ":a"),
    "flutter_test": _takes(flutter_test, main = "a.dart", package = ":a"),
    "flutter_web_app": _takes(flutter_web_app, app = ":a"),
    "flutter_web_bundle": _refuses(flutter_web_bundle, app = ":a"),
    "fortran_bench": _takes(fortran_bench, srcs = ["a.f90"]),
    "fortran_binary": _takes(fortran_binary, variants = [".debug_symbols"], srcs = ["a.f90"]),
    "fortran_fuzz_test": _takes(fortran_fuzz_test, on = "_bin", variants = ["_bin.debug_symbols"], srcs = ["a.f90"]),
    "fortran_library": _takes(fortran_library, srcs = ["a.f90"]),
    "fortran_test": _takes(fortran_test, srcs = ["a.f90"]),
    "fsharp_bench": _takes(fsharp_bench, srcs = ["A.fs"]),
    "fsharp_binary": _takes(fsharp_binary, srcs = ["A.fs"]),
    "fsharp_fuzz_test": _takes(fsharp_fuzz_test, srcs = ["A.fs"]),
    "fsharp_library": _takes(fsharp_library, srcs = ["A.fs"]),
    "fsharp_test": _takes(fsharp_test, srcs = ["A.fs"]),
    "go_bench": _takes(go_bench, on = "_bin", srcs = ["a_test.go"]),
    "go_binary": _takes(go_binary, srcs = ["a.go"]),
    "go_fuzz_test": _takes(go_fuzz_test, on = "_bin", srcs = ["a_test.go"], embed = [":a"]),
    "go_library": _takes(go_library, srcs = ["a.go"], importpath = "a"),
    "go_proto_library": _refuses(go_proto_library, proto = ":a_proto", importpath = "example.com/a"),
    "go_test": _takes(go_test, srcs = ["a_test.go"]),
    "haskell_bench": _takes(haskell_bench, on = "_bin", srcs = ["A.hs"]),
    "haskell_binary": _takes(haskell_binary, srcs = ["A.hs"]),
    "haskell_cabal_paths": _takes(haskell_cabal_paths, src = "a.cabal"),
    "haskell_library": _takes(haskell_library, srcs = ["A.hs"]),
    "haskell_test": _takes(haskell_test, srcs = ["A.hs"]),
    "helm_library": _wraps(helm_library, srcs = [":Chart.yaml"], release_name = "a"),
    "java_bench": _takes(java_bench, on = "_bin", srcs = ["A.java"]),
    "java_binary": _takes(java_binary, srcs = ["A.java"], main_class = "a.A"),
    "java_fuzz_test": _takes(java_fuzz_test, on = "_bin", srcs = ["A.java"], target_class = "a.A"),
    "java_grpc_library": _refuses(java_grpc_library, proto = ":a_proto", java_proto = ":a_java_proto"),
    "java_library": _takes(java_library, srcs = ["A.java"]),
    "java_proto_library": _refuses(java_proto_library, proto = ":a_proto"),
    "java_test": _takes(java_test, srcs = ["A.java"], test_class = "a.A"),
    "javascript_bench": _takes(javascript_bench, srcs = ["a.mjs"]),
    "javascript_binary": _takes(javascript_binary, srcs = ["a.js"], main = "a.js"),
    "javascript_extension": _takes(javascript_extension, srcs = ["a.cc"]),
    "javascript_fuzz_test": _takes(javascript_fuzz_test, on = "_bin", srcs = ["a.cjs"]),
    "javascript_library": _takes(javascript_library, srcs = ["a.js"]),
    "javascript_manifest": _refuses(javascript_manifest),
    "javascript_next_app": _refuses(javascript_next_app, srcs = ["a.js"], config = "a.config.mjs", node_modules = ["//:node_modules"]),
    "javascript_test": _takes(javascript_test, main = "a.mjs", runner = "node"),
    "javascript_vite_build": _refuses(javascript_vite_build, srcs = ["a.js"], config = "a.config.mjs", node_modules = "//:node_modules"),
    "javascript_wasm_bindgen_library": _refuses(javascript_wasm_bindgen_library, bindgen = ":a"),
    "javascript_web_app": _refuses(javascript_web_app, bindgen = ":a", html = "a.html"),
    "javascript_web_bundle": _refuses(javascript_web_bundle, app = ":a", bundler = ":b", bundler_args = ["--out={OUT}"]),
    "javascript_web_server": _refuses(javascript_web_server, app = ":a"),
    "julia_bench": _takes(julia_bench, srcs = ["a.jl"]),
    "julia_binary": _takes(julia_binary, srcs = ["a.jl"]),
    "julia_library": _takes(julia_library, srcs = ["A.jl"]),
    "julia_package_test": _takes(julia_package_test, library = ":a"),
    "julia_standalone_binary": _refuses(julia_standalone_binary, binary = ":a"),
    "julia_test": _takes(julia_test, srcs = ["a.jl"]),
    "kotlin_bench": _takes(kotlin_bench, on = "_bin", srcs = ["A.kt"]),
    "kotlin_binary": _takes(kotlin_binary, srcs = ["A.kt"], main_class = "a.AKt"),
    "kotlin_fuzz_test": _takes(kotlin_fuzz_test, on = "_bin", srcs = ["A.kt"], target_class = "a.A"),
    "kotlin_library": _takes(kotlin_library, srcs = ["A.kt"]),
    "kotlin_proto_library": _refuses(kotlin_proto_library, proto = ":a_proto", java_proto = ":a_java_proto"),
    "kotlin_test": _takes(kotlin_test, srcs = ["A.kt"], test_class = "a.A"),
    "kubernetes_library": _wraps(kubernetes_library, srcs = [":a.yaml"], deps = [":b"]),
    "lua_bench": _takes(lua_bench, main = "a.lua"),
    "lua_binary": _takes(lua_binary, main = "a.lua"),
    "lua_fuzz_test": _takes(lua_fuzz_test, on = "_bin", main = "a.lua"),
    "lua_library": _takes(lua_library, srcs = ["a.lua"]),
    "lua_test": _takes(lua_test, main = "a.lua"),
    "make_library": _wraps(make_library, srcs = [":Makefile"], deps = [":b"]),
    "mdx_build": _refuses(mdx_build, srcs = ["a.mdx"], config = "a.config.mjs", node_modules = "//:node_modules"),
    "mdx_library": _takes(mdx_library, srcs = ["a.mdx"]),
    "mdx_test": _takes(mdx_test, srcs = ["a.test.js"], node_modules = "//:node_modules", package_json = "//:package_json"),
    "msix_package": _refuses(msix_package, binary = ":a", identity_name = "A", logo = "a.png", notice = ["NOTICE.txt"], publisher = "CN=A", version = "1.0.0.0"),
    "msix_sign": _takes(msix_sign, package = ":a"),
    "ocaml_bench": _takes(ocaml_bench, main = "a.ml"),
    "ocaml_binary": _takes(ocaml_binary, main = "a.ml"),
    "ocaml_dune_library": _refuses(ocaml_dune_library, srcs = ["a.ml"], dune = ":a", libraries = ["a"], package = "a", workspace = "dune-project"),
    "ocaml_fuzz_test": _takes(ocaml_fuzz_test, main = "a.ml"),
    "ocaml_library": _takes(ocaml_library, manifest = [":a"]),
    "ocaml_module": _takes(ocaml_module, src = "a.ml"),
    "ocaml_ppx": _refuses(ocaml_ppx, libraries = ["a"], deps = [":a"]),
    "ocaml_signature": _takes(ocaml_signature, src = "a.mli"),
    "ocaml_test": _takes(ocaml_test, main = "a.ml"),
    "perl_bench": _takes(perl_bench, srcs = ["a.pl"]),
    "perl_binary": _takes(perl_binary, srcs = ["a.pl"]),
    "perl_library": _takes(perl_library, srcs = ["lib/A.pm"]),
    "perl_test": _takes(perl_test, srcs = ["a.t"]),
    "php_bench": _takes(php_bench, srcs = ["ABench.php"]),
    "php_binary": _takes(php_binary, main = "a.php"),
    "php_fuzz_test": _takes(php_fuzz_test, main = "a.php"),
    "php_library": _takes(php_library, srcs = ["A.php"]),
    "php_test": _takes(php_test, srcs = ["ATest.php"]),
    "powershell_bench": _takes(powershell_bench, srcs = ["a.ps1"]),
    "powershell_binary": _takes(powershell_binary, srcs = ["a.ps1"]),
    "powershell_library": _takes(powershell_library, srcs = ["a.psm1"]),
    "powershell_source_library": _wraps(powershell_source_library, srcs = [":a.ps1"], deps = [":b"]),
    "powershell_test": _takes(powershell_test, srcs = ["a.Tests.ps1"]),
    "protobuf_library": _refuses(protobuf_library, srcs = ["a.proto"]),
    "python_bench": _takes(python_bench, srcs = ["a.py"]),
    "python_binary": _takes(python_binary, srcs = ["a.py"], main = "a.py"),
    "python_extension": _takes(python_extension, srcs = ["a.cc"]),
    "python_fuzz_test": _takes(python_fuzz_test, on = "_bin", srcs = ["a.py"], main = "a.py"),
    "python_grpc_library": _takes(python_grpc_library, proto = ":a_proto", py_proto = ":a_py_proto"),
    "python_library": _takes(python_library, srcs = ["a.py"]),
    "python_metadata": _refuses(python_metadata, distribution = "a", version = "1"),
    "python_proto_library": _refuses(python_proto_library, proto = ":a_proto"),
    "python_test": _takes(python_test, srcs = ["a.py"], main = "a.py", runner = "plain"),
    "qt_bundle": _refuses(qt_bundle, binary = ":a"),
    "qt_cc_binary": _refuses(qt_cc_binary, srcs = ["a.cc"]),
    "qt_cc_library": _refuses(qt_cc_library, hdrs = ["a.h"]),
    "qt_cc_test": _refuses(qt_cc_test, srcs = ["a.cc"]),
    "qt_qml_module": _refuses(qt_qml_module, qml_srcs = ["A.qml"], uri = "A"),
    "qt_rust_cc_library": _refuses(qt_rust_cc_library, bridges = ["a.rs"], rust = ":a"),
    "qt_rust_library": _refuses(qt_rust_library, srcs = ["a.rs"], bridges = ["b.rs"], crate_root = "a.rs", uri = "A.Rust"),
    "rego_bench": _refuses(rego_bench, srcs = ["a_test.rego"]),
    "rego_library": _wraps(rego_library, srcs = [":a.rego"], data = [":a.json"]),
    "rego_test": _refuses(rego_test, srcs = ["a_test.rego"]),
    "rst_library": _wraps(rst_library, srcs = [":a.rst"], deps = [":b"]),
    "ruby_bench": _takes(ruby_bench, srcs = ["a.rb"]),
    "ruby_binary": _takes(ruby_binary, srcs = ["a.rb"], main = "a.rb"),
    "ruby_fuzz_test": _takes(ruby_fuzz_test, on = "_bin", main = "a.rb"),
    "ruby_library": _takes(ruby_library, srcs = ["a.rb"]),
    "ruby_test": _takes(ruby_test, srcs = ["a.rb"]),
    "rust_bench": _takes(rust_bench, on = "_bin", srcs = ["a.rs"], crate_root = "a.rs"),
    "rust_binary": _takes(rust_binary, variants = [".debug_symbols"], srcs = ["a.rs"]),
    "rust_build_script": _refuses(rust_build_script, srcs = ["build.rs"], crate_name = "build_script_a", crate_root = "build.rs", edition = "2021", pkg_name = "a", version = "0.1.0"),
    "rust_fuzz_test": _takes(rust_fuzz_test, on = "_bin", variants = ["_bin_crate"], srcs = ["a.rs"], crate_root = "a.rs"),
    "rust_library": _takes(rust_library, srcs = ["a.rs"]),
    "rust_proc_macro": _takes(rust_proc_macro, srcs = ["a.rs"], crate_root = "a.rs"),
    "rust_shared_library": _takes(rust_shared_library, srcs = ["a.rs"], crate_root = "a.rs"),
    "rust_static_library": _takes(rust_static_library, srcs = ["a.rs"]),
    "rust_test": _takes(rust_test, crate = ":a"),
    "rust_proto_library": _refuses(rust_proto_library, proto = ":a_proto"),
    "rust_proto_transform": _refuses(rust_proto_transform),
    "rust_wasm_bindgen_binary": _refuses(rust_wasm_bindgen_binary, srcs = ["a.rs"], crate_root = "a.rs"),
    "rust_wasm_bindgen_test": _refuses(rust_wasm_bindgen_test, crate = ":a"),
    "scala_bench": _takes(scala_bench, on = "_bin", srcs = ["A.scala"]),
    "scala_binary": _takes(scala_binary, srcs = ["A.scala"], main_class = "a.A"),
    "scala_fuzz_test": _takes(scala_fuzz_test, on = "_bin", srcs = ["A.scala"], target_class = "a.A"),
    "scala_library": _takes(scala_library, srcs = ["A.scala"]),
    "scala_test": _takes(scala_test, srcs = ["ATest.scala"]),
    "sql_library": _wraps(sql_library, srcs = [":a.sql"], dialect = "postgresql"),
    "svelte_build": _refuses(svelte_build, srcs = ["a.svelte"], config = "a.config.mjs", node_modules = "//:node_modules"),
    "svelte_library": _takes(svelte_library, srcs = ["a.svelte"]),
    "svelte_test": _takes(svelte_test, srcs = ["a.test.js"], node_modules = "//:node_modules", package_json = "//:package_json"),
    "swift_bench": _takes(swift_bench, on = "_bin", srcs = ["a.swift"]),
    "swift_binary": _takes(swift_binary, srcs = ["a.swift"]),
    "swift_fuzz_test": _takes(swift_fuzz_test, on = "_bin", srcs = ["a.swift"]),
    "swift_library": _takes(swift_library, srcs = ["a.swift"], module_name = "A"),
    "swift_source_library": _wraps(swift_source_library, srcs = [":a.swift"], deps = [":b"]),
    "swift_test": _takes(swift_test, srcs = ["a.swift"]),
    "terraform_library": _wraps(terraform_library, srcs = [":a.tf"], deps = [":b"]),
    "thrift_library": _wraps(thrift_library, srcs = [":a.thrift"], deps = [":b"]),
    "thrift_rust_library": _refuses(thrift_rust_library, library = ":a"),
    "twirl_library": _takes(twirl_library, srcs = ["a.scala.html"]),
    "typescript_bench": _takes(typescript_bench, srcs = ["bench.ts"], package_json = "//:package_json", tsconfig = "tsconfig.json"),
    "typescript_binary": _takes(typescript_binary, srcs = ["binary.ts"], tsconfig = "tsconfig.json"),
    "typescript_config": _refuses(typescript_config, src = "tsconfig.json"),
    "typescript_fuzz_test": _takes(typescript_fuzz_test, on = "_bin", srcs = ["fuzz.ts"], tsconfig = "tsconfig.json"),
    "typescript_library": _takes(typescript_library, srcs = ["library.ts"], tsconfig = "tsconfig.json"),
    "typescript_playwright_test": _takes(typescript_playwright_test, srcs = ["a.spec.ts"], app = ":a", config = "playwright.config.ts", package_json = "//:package_json"),
    "typescript_test": _takes(typescript_test, srcs = ["test.ts"], main = "test.js", runner = "node", tsconfig = "tsconfig.json"),
    "vue_build": _refuses(vue_build, srcs = ["a.vue"], ssr_entry = "a.js", config = "a.config.mjs", node_modules = "//:node_modules"),
    "vue_library": _takes(vue_library, srcs = ["a.vue"]),
    "vue_nuxt_app": _refuses(vue_nuxt_app, srcs = ["a.vue"], node_modules = ["//:node_modules"]),
    "vue_test": _takes(vue_test, srcs = ["a.test.js"], node_modules = "//:node_modules", package_json = "//:package_json"),
    "zig_bench": _takes(zig_bench, on = "_bin_unoptimized", main = "a.zig"),
    "zig_binary": _takes(zig_binary, main = "a.zig"),
    "zig_library": _takes(zig_library, main = "a.zig"),
    "zig_test": _takes(zig_test, main = "a.zig"),
}

def _declare(name, row):
    before = {target: True for target in native.existing_rules().keys()}
    row.macro(name = name, **(row.kwargs | _NEVER_BUILT))
    return {target: rule for target, rule in native.existing_rules().items() if target not in before}

def _check_shared(name, targets):
    """Checks that the public targets of a macro hold deprecation, and that they and the private program hold target_compatible_with."""
    public = [name + suffix for suffix in _PUBLIC_SUFFIXES if name + suffix in targets]
    built = public + [name + "_bin" for _ in [0] if name + "_bin" in targets]
    return expect_equal(
        name + ": deprecation reaches the public targets, and target_compatible_with those and the private program",
        {
            "deprecation": [target for target in public if targets[target].get("deprecation") == _DEPRECATION],
            "target_compatible_with": [target for target in built if "@platforms//os:none" in str(targets[target].get("target_compatible_with"))],
        },
        {"deprecation": public, "target_compatible_with": built},
    )

def _check_wrapped(name, row, targets):
    """Checks that a macro of _wraps declares only its target, with the kind of its name and every attribute, next to its check targets."""
    kinds = {target: rule["kind"] for target, rule in targets.items() if "dx-check" not in rule["tags"]}
    return expect_equal(
        name + ": the macro declares one target of its own kind with every attribute",
        {"attrs": {attr: _plain(targets[name].get(attr)) for attr in row.kwargs}, "kinds": kinds},
        {"attrs": row.kwargs, "kinds": {name: name}},
    )

def _plain(value):
    return list(value) if type(value) == "tuple" else value

def _check(name, row, targets):
    if not row.takes:
        return expect_false(name + ": the public rule has min_os", "min_os" in targets[name])
    holders = []
    for public in [name + row.on] + [name + variant for variant in row.variants]:
        is_library = targets[public].get("sets_min_os") == False
        holders += [public, public + "_min_os"] if is_library else [public]
    return expect_equal(
        name + ": min_os and platforms reach the public target, and the one //... builds for a library",
        {
            "min_os": sorted([target for target, rule in targets.items() if rule.get("min_os") == _MIN_OS]),
            "platforms": sorted([target for target, rule in targets.items() if list(rule.get("platforms") or []) == _PLATFORMS]),
        },
        {"min_os": sorted(holders + [target.format(name) for target in row.min_os_on]), "platforms": holders},
    )

def entry_macros_tests(name, size):
    """Declares a target with every macro of ENTRY_MACROS and checks which targets hold min_os, platforms, deprecation and target_compatible_with."""
    checks = []
    for macro, row in ENTRY_MACROS.items():
        targets = _declare(macro, row)
        checks += [_check(macro, row, targets), _check_shared(macro, targets)]
        if row.wraps:
            checks.append(_check_wrapped(macro, row, targets))
    starlark_test(
        name = name,
        size = size,
        checks = checks,
        mode = "unit",
    )
