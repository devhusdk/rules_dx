"""The test that a prebuilt recipe rebuilds to the bytes it ships."""

load("//tools/testing:rebuilt_identical.bzl", "rebuilt_identical_test")

visibility("private")

def prebuilt_reproducible_test(name, recipe, **kwargs):
    """Builds recipe a second time in another output tree and exec configuration, and fails with the file and offset of each first differing byte."""
    rebuilt_identical_test(
        name = name,
        size = "small",
        in_exec = True,
        targets = [recipe],
        **kwargs,
    )
