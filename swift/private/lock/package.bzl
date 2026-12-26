"""The Swift targets of one package in the swiftpm hub."""

load("//swift/private:defs.bzl", _swift_package_library = "swift_package_library")

visibility("public")

swift_package_library = _swift_package_library
