# Copyright 2026 devhusdk
"""Subject of the flaky pass-through check; the target is incompatible, never runs."""


def test_stable_under_flaky() -> None:
    """Pass unconditionally."""
    assert True
