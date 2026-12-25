"""Public Thrift API."""

load(
    "//thrift/private:codegen.bzl",
    _thrift_cc_library = "thrift_cc_library",
    _thrift_java_library = "thrift_java_library",
    _thrift_rust_library = "thrift_rust_library",
)
load(
    "//thrift/private:defs.bzl",
    _thrift_library = "thrift_library",
)
load(
    "//thrift/private:providers.bzl",
    _ThriftInfo = "ThriftInfo",
)

ThriftInfo = _ThriftInfo
thrift_cc_library = _thrift_cc_library
thrift_java_library = _thrift_java_library
thrift_library = _thrift_library
thrift_rust_library = _thrift_rust_library
