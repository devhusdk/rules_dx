"""The test that a prebuilt recipe rebuilds to the bytes it ships."""

load("//tools/testing:rebuilt_identical.bzl", "rebuilt_identical_test")

visibility("private")

def prebuilt_reproducible_test(name, recipe, **kwargs):
    """Builds recipe a second time in another output tree and exec configuration, and fails when a byte of it differs.

    Each build has its own output paths, so every action has its own key and runs again, and the test reruns only when
    the recipe's inputs change. A failure names each differing file and the offset of its first differing byte.

    Args:
        name: Name of the test.
        recipe: Recipe whose outputs must not depend on where they are built.
        **kwargs: Common test attributes.
    """
    rebuilt_identical_test(
        name = name,
        size = "small",
        in_exec = True,
        target = recipe,
        **kwargs
    )
