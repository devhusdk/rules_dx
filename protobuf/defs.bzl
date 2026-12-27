"""Public Protocol Buffers API."""

load("//protobuf/private:defs.bzl", _protobuf_library = "protobuf_library")
load("//tools/docs/protobuf:defs.bzl", _protobuf_docs = "protobuf_docs")

protobuf_docs = _protobuf_docs
protobuf_library = _protobuf_library
