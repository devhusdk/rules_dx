"""pytest roots itself in the runfiles tree, never in the execroot above it."""

import os
import stat
from pathlib import Path

import pytest


@pytest.fixture
def unreadable_sibling(request: pytest.FixtureRequest):
    """An entry beside the test's tree that pytest cannot read."""
    root = Path(request.config.rootpath)
    sibling = root.parent / "unreadable_rootdir_sibling"
    try:
        sibling.mkdir()
    except OSError:
        yield None
        return
    sibling.chmod(0)
    try:
        yield sibling
    finally:
        sibling.chmod(stat.S_IRWXU)
        sibling.rmdir()


def test_rootdir_is_the_runfiles_root(
    unreadable_sibling: Path | None, request: pytest.FixtureRequest
) -> None:
    """The rootdir is the directory the launcher started in."""
    assert Path(request.config.rootpath).resolve() == Path(os.getcwd()).resolve()
