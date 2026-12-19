"""Tests that a quality lint run on one fixture in two configurations gives the same results."""

import json
import os
from pathlib import Path


def manifest(variable: str) -> dict[str, list[str]]:
    """Return the manifest the environment variable names."""
    loaded = json.loads(Path(os.environ[variable]).read_text(encoding="utf-8"))
    assert isinstance(loaded, dict)
    return {str(key): [str(path) for path in paths] for key, paths in loaded.items()}


def files(variable: str, key: str) -> dict[str, bytes]:
    """Return the bytes of each file the manifest in variable lists under key, by basename."""
    return {
        Path(path).name: Path(path).read_bytes() for path in manifest(variable)[key]
    }


def test_the_configurations_are_distinct() -> None:
    """Both configurations write below their own output root, so equal files cannot be one shared output."""
    first, second = manifest("FIRST")["roots"], manifest("SECOND")["roots"]
    assert first
    assert second
    assert not set(first) & set(second)


def test_the_results_are_identical() -> None:
    """The lint gives the same results in both configurations."""
    results = files("FIRST", "results")
    assert results
    assert results == files("SECOND", "results")
