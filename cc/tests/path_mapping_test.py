"""Tests that the runtime compiles ran path mapped, read the same files in both configurations and left no configuration path behind."""

import os
import re
from pathlib import Path

_CONFIG = re.compile(r"bazel-out/([^/\s]+)/")


def dependency_files(variable: str) -> dict[str, str]:
    """Return the text of each dependency file in variable, by its path below the configuration directory."""
    found = {}
    for path in os.environ[variable].split():
        _, _, below = path.partition("/" + variable.lower() + "/")
        found[below] = Path(path).read_text(encoding="utf-8")
    return found


class TestDependencyFiles:
    """Tests for the dependency files clang wrote for each runtime compile."""

    def test_both_configurations_compile_the_same_sources(self) -> None:
        """Check the two configurations write one dependency file per compile, for C and C++."""
        first = dependency_files("FIRST")
        assert sorted(first) == sorted(dependency_files("SECOND"))
        sources = {
            next(
                part for part in text.split(":", 1)[1].split() if part != "\\"
            ).rpartition(".")[2]
            for text in first.values()
        }
        assert {"c", "cpp", "S"} <= sources, sorted(sources)

    def test_clang_saw_only_mapped_paths(self) -> None:
        """Check every output path clang was given and every header it read is under bazel-out/cfg."""
        for variable in ("FIRST", "SECOND"):
            for name, text in dependency_files(variable).items():
                target = text.split(":", 1)[0]
                assert target.startswith("bazel-out/cfg/"), f"{name}: {target}"
                assert set(_CONFIG.findall(text)) == {"cfg"}, (
                    f"{name}: {sorted(set(_CONFIG.findall(text)))}"
                )

    def test_configurations_match_once_mapped(self) -> None:
        """Check each compile wrote the same dependency file in both configurations."""
        first = dependency_files("FIRST")
        for name, text in dependency_files("SECOND").items():
            assert text == first[name], name
