"""A test file that collect_ignore names."""


def test_never_collected() -> None:
    """Fails when pytest collects it."""
    raise AssertionError("collect_ignore names this file")
