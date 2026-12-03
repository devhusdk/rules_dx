# Copyright 2026 devhusdk
"""Thin entry fixture test."""

import helper


def test_suffix() -> None:
    """The suffix wraps the tag."""
    assert helper.suffix("x") == "<x>"
