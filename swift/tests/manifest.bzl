"""Lets a Swift library compile a `Package.swift`."""

visibility(["//swift/tests/..."])

# Why: SwiftPM compiles a manifest as a script, whose top-level variables belong to the main actor; rules_swift compiles a library.
def manifest_copts(tools_version):
    """Returns the options that compile a manifest of a `swift-tools-version` against the `PackageDescription` module of the Linux toolchain."""
    options = ["-default-isolation", "MainActor", "-package-description-version", tools_version]
    return options + select({
        "//swift/private/platforms:is_linux_%s" % cpu: ["-I" + Label("@dx_swift_linux_%s//:files" % cpu).repo_root + "/usr/lib/swift/pm/ManifestAPI"]
        for cpu in ["aarch64", "x86_64"]
    })
