"""The generation test every Gazelle language package declares."""

load("@gazelle//:def.bzl", "gazelle_generation_test")

visibility(["//gazelle/..."])

def language_generation_test(name, size = "small", testdata_visibility = None):
    """Declares the generation_testdata filegroup and the test that runs the repository's Gazelle binary on it."""
    native.filegroup(
        name = "generation_testdata",
        srcs = native.glob(["testdata/**"]),
        visibility = testdata_visibility,
    )
    gazelle_generation_test(
        name = name,
        size = size,
        gazelle_binary = "@dx_gazelle//:gazelle",
        tags = ["no-coverage"],
        test_data = [":generation_testdata"],
    )
