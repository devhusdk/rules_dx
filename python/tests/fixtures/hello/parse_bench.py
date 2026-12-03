# Copyright 2026 devhusdk
"""Benchmark fixture for python_bench."""

from collections.abc import Callable


def test_parse(benchmark: Callable[..., object]) -> None:
    """Time one parse."""
    benchmark(int, "42")
