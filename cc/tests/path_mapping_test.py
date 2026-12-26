"""Tests that the runtime and consumer compiles ran path mapped, read the same files and module maps in both configurations and left no configuration path behind."""

import json
import os
import re
from pathlib import Path
from typing import Any

_CONFIG = re.compile(r"bazel-out/([^/\s]+)/")


def manifest(variable: str) -> dict[str, Any]:
    """Return the manifest in variable."""
    content: dict[str, Any] = json.loads(
        Path(os.environ[variable]).read_text(encoding="utf-8")
    )
    return content


def listed(variable: str, key: str) -> dict[str, str]:
    """Return the text of each file the manifest in variable lists under key, by its path below the configuration directory."""
    files = [str(path) for path in manifest(variable)[key]]
    found: dict[str, str] = {}
    for path in files:
        _, _, below = path.partition("/" + variable.lower() + "/")
        found[below] = Path(path).read_text(encoding="utf-8")
    return found


def dependency_files(variable: str) -> dict[str, str]:
    """Return the text of each dependency file the manifest in variable lists, by its path below the configuration directory."""
    files = listed(variable, "files")
    assert files, f"{variable} lists no dependency file"
    return files


def module_maps(variable: str) -> dict[str, str]:
    """Return the text of each generated module map the runtime compiles read, none for clang-cl, by its path below the configuration directory."""
    maps = listed(variable, "module_maps")
    assert bool(maps) == manifest(variable)["reads_module_maps"], (
        f"{variable} lists {len(maps)} module maps"
    )
    return maps


class TestDependencyFiles:
    """Tests for the dependency files clang wrote for each runtime compile."""

    def test_both_configurations_compile_the_same_sources(self) -> None:
        """Check the two configurations write one dependency file per compile."""
        assert sorted(dependency_files("FIRST")) == sorted(dependency_files("SECOND"))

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


class TestModuleMaps:
    """Tests for the generated module maps the runtime compiles read."""

    def test_module_maps_name_only_mapped_paths(self) -> None:
        """Check every module map names generated files under bazel-out/cfg, the paths the mapped compiles see."""
        for variable in ("FIRST", "SECOND"):
            for name, text in module_maps(variable).items():
                assert set(_CONFIG.findall(text)) <= {"cfg"}, (
                    f"{name}: {sorted(set(_CONFIG.findall(text)))}"
                )

    def test_configurations_match_once_mapped(self) -> None:
        """Check each module map is the same in both configurations, so the compiles that read it hit the cache."""
        first = module_maps("FIRST")
        second = module_maps("SECOND")
        assert sorted(first) == sorted(second)
        for name, text in second.items():
            assert text == first[name], name
