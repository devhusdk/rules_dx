"""Public Swift API."""

load("@rules_swift//swift:swift_interop_hint.bzl", _swift_interop_hint = "swift_interop_hint")
load("@rules_swift//swift:swift_library_group.bzl", _swift_library_group = "swift_library_group")
load("//swift/private:defs.bzl", _swift_bench = "swift_bench", _swift_binary = "swift_binary", _swift_fuzz_test = "swift_fuzz_test", _swift_library = "swift_library", _swift_source_library = "swift_source_library", _swift_test = "swift_test")

swift_bench = _swift_bench
swift_binary = _swift_binary
swift_fuzz_test = _swift_fuzz_test
swift_interop_hint = _swift_interop_hint
swift_library = _swift_library
swift_library_group = _swift_library_group
swift_source_library = _swift_source_library
swift_test = _swift_test
