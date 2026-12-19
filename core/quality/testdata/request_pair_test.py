"""Tests that a quality lint run on one fixture in two configurations writes the same request and results, so its spawns share one cache key."""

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


def test_the_request_names_generated_files_by_mapped_path() -> None:
    """The request names generated list files by a path without a configuration."""
    requests = files("FIRST", "requests")
    assert requests
    for text in requests.values():
        assert b'"bazel-out/cfg/bin/' in text


def test_the_requests_are_identical() -> None:
    """The request bytes do not depend on the configuration."""
    assert files("FIRST", "requests") == files("SECOND", "requests")


def test_the_results_are_identical() -> None:
    """The lint runs the mapped request to the same results in both configurations."""
    results = files("FIRST", "results")
    assert results
    assert results == files("SECOND", "results")
