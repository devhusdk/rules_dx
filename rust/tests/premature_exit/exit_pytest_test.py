"""A suite that ends the pytest session after a failure."""

import os

import pytest


def test_fails() -> None:
    """Fail when the environment asks for an early end."""
    assert "EXIT_EARLY" not in os.environ


def test_exits() -> None:
    """End the session when the environment asks for it."""
    if "EXIT_EARLY" in os.environ:
        pytest.exit("done", returncode=0)
