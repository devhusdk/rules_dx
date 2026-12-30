"""The upstream rules that public rules pass their attributes on to, for the API reference.

Each name is the one `upstream.json` maps. Where upstream exports only a macro that forwards everything, the rule behind it is loaded instead.
"""

load("@aspect_rules_jest//jest:defs.bzl", _jest_test = "jest_test")
load("@aspect_rules_jest//jest/private:jest_test.bzl", _jest_test_rule = "jest_test")
load("@aspect_rules_js//js:defs.bzl", _js_library = "js_library")
load("@aspect_rules_js//js/private:js_binary.bzl", _js_binary = "js_binary", _js_test = "js_test")
load("@aspect_rules_ts//ts:defs.bzl", _ts_project = "ts_project", _ts_project_rule = "ts_project_rule")
load("@protobuf//bazel/private:proto_library_rule.bzl", _proto_library = "proto_library")
load("@rules_android//rules/android_library:rule.bzl", _android_library = "android_library")
load("@rules_apple//apple:ios.bzl", _ios_unit_test = "ios_unit_test")
load("@rules_cc//cc:defs.bzl", _cc_library = "cc_library", _cc_shared_library = "cc_shared_library")
load("@rules_cc//cc:objc_library.bzl", _objc_library = "objc_library")
load("@rules_cc//cc/private/rules_impl:cc_binary.bzl", _cc_binary = "cc_binary")
load("@rules_cc//cc/private/rules_impl:cc_test.bzl", _cc_test = "cc_test")
load("@rules_cuda//cuda:defs.bzl", _cuda_library = "cuda_library", _cuda_objects = "cuda_objects")
load("@rules_d//d:defs.bzl", _d_binary = "d_binary", _d_library = "d_library", _d_test = "d_test")
load("@rules_dotnet//dotnet/private/rules/csharp:binary.bzl", _csharp_binary = "csharp_binary")
load("@rules_dotnet//dotnet/private/rules/csharp:library.bzl", _csharp_library = "csharp_library")
load("@rules_dotnet//dotnet/private/rules/csharp:test.bzl", _csharp_test = "csharp_test")
load("@rules_dotnet//dotnet/private/rules/fsharp:binary.bzl", _fsharp_binary = "fsharp_binary")
load("@rules_dotnet//dotnet/private/rules/fsharp:library.bzl", _fsharp_library = "fsharp_library")
load("@rules_dotnet//dotnet/private/rules/fsharp:test.bzl", _fsharp_test = "fsharp_test")
load("@rules_go//go:def.bzl", _go_library = "go_library", _go_test = "go_test")
load("@rules_go//go/private/rules:binary.bzl", _go_binary = "go_binary")
load("@rules_haskell//haskell:defs.bzl", _haskell_binary = "haskell_binary", _haskell_library = "haskell_library", _haskell_test = "haskell_test")
load("@rules_java//java/bazel/rules:bazel_java_binary.bzl", _java_binary = "java_binary")
load("@rules_java//java/bazel/rules:bazel_java_library.bzl", _java_library = "java_library")
load("@rules_java//java/bazel/rules:bazel_java_test.bzl", _java_test = "java_test")
load("@rules_julia//julia:defs.bzl", _julia_binary = "julia_binary", _julia_library = "julia_library", _julia_test = "julia_test")
load("@rules_kotlin//kotlin:jvm.bzl", _kt_jvm_binary = "kt_jvm_binary", _kt_jvm_library = "kt_jvm_library", _kt_jvm_test = "kt_jvm_test")
load("@rules_perl//perl:defs.bzl", _perl_binary = "perl_binary", _perl_library = "perl_library", _perl_test = "perl_test")
load("@rules_powershell//powershell:defs.bzl", _pwsh_binary = "pwsh_binary", _pwsh_library = "pwsh_library", _pwsh_test = "pwsh_test")
load("@rules_py//py:defs.bzl", _py_library = "py_library", _py_pytest_test = "py_pytest_test", _py_unittest_test = "py_unittest_test")
load("@rules_py//py/private:py_library.bzl", _py_library_rule = "py_library")
load("@rules_py//py/private/py_venv:defs.bzl", _py_binary = "py_venv_exec", _py_test = "py_venv_exec_test")
load("@rules_ruby//ruby:defs.bzl", _rb_binary = "rb_binary", _rb_library = "rb_library", _rb_test = "rb_test")
load("@rules_rust//rust/private:rust.bzl", _rust_binary = "rust_binary", _rust_library = "rust_library", _rust_proc_macro = "rust_proc_macro", _rust_shared_library = "rust_cdylib_library", _rust_static_library = "rust_static_library", _rust_test = "rust_test")
load("@rules_scala//scala:scala.bzl", _scala_binary = "scala_binary", _scala_library = "scala_library", _scala_test = "scala_test")
load("@rules_swift//swift:swift_binary.bzl", _swift_binary = "swift_binary")
load("@rules_swift//swift:swift_library.bzl", _swift_library = "swift_library")
load("@rules_swift//swift:swift_test.bzl", _swift_test = "swift_test")
load("@rules_zig//zig:defs.bzl", _zig_binary = "zig_binary", _zig_library = "zig_library", _zig_test = "zig_test")

visibility("private")

android_library = _android_library
cc_binary = _cc_binary
cc_library = _cc_library
cc_shared_library = _cc_shared_library
cc_test = _cc_test
csharp_binary = _csharp_binary
csharp_library = _csharp_library
csharp_test = _csharp_test
cuda_library = _cuda_library
cuda_objects = _cuda_objects
d_binary = _d_binary
d_library = _d_library
d_test = _d_test
fsharp_binary = _fsharp_binary
fsharp_library = _fsharp_library
fsharp_test = _fsharp_test
go_binary = _go_binary
go_library = _go_library
go_test = _go_test
haskell_binary = _haskell_binary
haskell_library = _haskell_library
haskell_test = _haskell_test
ios_unit_test = _ios_unit_test
java_binary = _java_binary
java_library = _java_library
java_test = _java_test
jest_test = _jest_test
jest_test_rule = _jest_test_rule
js_binary = _js_binary
js_library = _js_library
js_test = _js_test
julia_binary = _julia_binary
julia_library = _julia_library
julia_test = _julia_test
kt_jvm_binary = _kt_jvm_binary
kt_jvm_library = _kt_jvm_library
kt_jvm_test = _kt_jvm_test
objc_library = _objc_library
perl_binary = _perl_binary
perl_library = _perl_library
perl_test = _perl_test
proto_library = _proto_library
pwsh_binary = _pwsh_binary
pwsh_library = _pwsh_library
pwsh_test = _pwsh_test
py_binary = _py_binary
py_library = _py_library
py_library_rule = _py_library_rule
py_pytest_test = _py_pytest_test
py_test = _py_test
py_unittest_test = _py_unittest_test
rb_binary = _rb_binary
rb_library = _rb_library
rb_test = _rb_test
rust_binary = _rust_binary
rust_library = _rust_library
rust_proc_macro = _rust_proc_macro
rust_shared_library = _rust_shared_library
rust_static_library = _rust_static_library
rust_test = _rust_test
scala_binary = _scala_binary
scala_library = _scala_library
scala_test = _scala_test
swift_binary = _swift_binary
swift_library = _swift_library
swift_test = _swift_test
ts_project = _ts_project
ts_project_rule = _ts_project_rule
zig_binary = _zig_binary
zig_library = _zig_library
zig_test = _zig_test
