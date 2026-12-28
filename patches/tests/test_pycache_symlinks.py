"""Tests for the batched pycache directories of rules_python's python_repository."""

import ast
import os
import tempfile
import types
from collections.abc import Callable
from pathlib import Path
from typing import override

from link_directory import link_directory


class FakePath:
    """The repository_ctx path API over a real directory."""

    def __init__(self, path: Path) -> None:
        """Wrap path."""
        self.path = path

    @override
    def __str__(self) -> str:
        """Return the path as Starlark's str() does."""
        return str(self.path)

    @property
    def basename(self) -> str:
        """Return the last path element."""
        return self.path.name

    @property
    def is_dir(self) -> bool:
        """Return whether the path is a directory."""
        return self.path.is_dir()

    def get_child(self, name: str) -> "FakePath":
        """Return the child path."""
        return FakePath(self.path / name)

    def readdir(self) -> list["FakePath"]:
        """Return the directory entries."""
        return [FakePath(child) for child in sorted(self.path.iterdir())]


class FakeRepoUtils:
    """The repo_utils calls python_repository makes, run against the file system."""

    def __init__(self, root: Path) -> None:
        """Record processes run in the repository rooted at root."""
        self.root = root
        self.mkdir_processes: list[list[str]] = []

    def which_checked(self, _rctx: object, name: str) -> str:
        """Return the tool name."""
        return name

    def repo_root_relative_path(self, _rctx: object, path: FakePath) -> str:
        """Return path relative to the repository root."""
        return str(path.path.relative_to(self.root))

    def mkdir(self, _rctx: object, path: FakePath) -> FakePath:
        """Make one directory in its own process."""
        self.mkdir_processes.append(["mkdir", "-p", str(path)])
        path.path.mkdir(parents=True, exist_ok=True)
        return path

    def execute_checked(
        self, _rctx: object, op: str, arguments: list[str], logger: object
    ) -> None:
        """Run the mkdir processes python_repository asks for."""
        del logger
        assert arguments[:2] == ["mkdir", "-p"], op
        self.mkdir_processes.append(arguments)
        for directory in arguments[2:]:
            Path(directory).mkdir(parents=True, exist_ok=True)


class FakeRctx:
    """The repository_ctx calls the pycache step makes."""

    def __init__(self, root: Path) -> None:
        """Serve the repository rooted at root."""
        self.root = root

    def path(self, label: str) -> FakePath:
        """Return a path in the repository."""
        return FakePath(self.root / label)

    def delete(self, path: FakePath) -> None:
        """Delete path if it exists."""
        if path.path.is_symlink() or path.path.is_file():
            path.path.unlink()

    def symlink(self, target: FakePath, link: FakePath) -> None:
        """Link link to target; Bazel links a directory with a junction on Windows."""
        link_directory(link.path, target.path)


class FakeLogger:
    """A logger that drops messages."""

    def info(self, _message: Callable[[], str]) -> None:
        """Drop the message."""


def create_pycache_symlinks(
    rctx: FakeRctx, repo_utils: FakeRepoUtils, pycache_root: FakePath
) -> None:
    """Run the patched rules_python _create_pycache_symlinks against fakes."""
    (source,) = (
        Path(path)
        for path in os.environ["RULES_PYTHON_BZL"].split()
        if path.endswith("/python/private/python_repository.bzl")
    )
    module = ast.parse(source.read_text(encoding="utf-8"))
    function = next(
        node
        for node in module.body
        if isinstance(node, ast.FunctionDef) and node.name == "_create_pycache_symlinks"
    )
    scope: dict[str, object] = {
        "_get_pycache_root": lambda _rctx: pycache_root,
        "repo_utils": repo_utils,
    }
    code = compile(
        ast.Module(body=[function], type_ignores=[]), "python_repository.bzl", "exec"
    )
    (body,) = (const for const in code.co_consts if isinstance(const, types.CodeType))
    types.FunctionType(body, scope)(rctx, FakeLogger())


class TestPycacheSymlinks:
    """Tests for the batched pycache directories."""

    def test_each_package_links_to_its_own_cache_with_fewer_processes_than_packages(
        self,
    ) -> None:
        """Check every package gets a cache directory while mkdir runs in batches."""
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch).resolve()
            repo = root / "repo"
            packages = [repo / "lib" / f"pkg{index}" for index in range(120)]
            for package in packages:
                package.mkdir(parents=True)
                (package / "__init__.py").write_text("", encoding="utf-8")
            cache = root / "cache"
            repo_utils = FakeRepoUtils(repo)
            create_pycache_symlinks(FakeRctx(repo), repo_utils, FakePath(cache))
            for package in packages:
                link = package / "__pycache__"
                assert (
                    link.resolve() == cache / package.relative_to(repo) / "__pycache__"
                )
                assert link.resolve().is_dir()
            assert 0 < len(repo_utils.mkdir_processes) < len(packages)
