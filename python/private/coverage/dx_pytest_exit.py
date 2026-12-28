"""pytest plugin that fails a test process which ends before its session."""

import os
from collections.abc import Callable
from importlib import import_module
from pathlib import Path
from typing import Protocol


class _Session(Protocol):
    """The slice of pytest.Session the plugin uses."""

    exitstatus: int
    testsfailed: int


_Finish = Callable[[_Session], None]

_hookimpl: Callable[..., Callable[[_Finish], _Finish]] = import_module(
    "pytest"
).hookimpl


def _keep_from_children() -> None:
    """Take this plugin out of the environment that child processes get."""
    plugins = os.environ["PYTEST_PLUGINS"].split(",")
    plugins.remove(__name__)
    if plugins:
        os.environ["PYTEST_PLUGINS"] = ",".join(plugins)
    else:
        del os.environ["PYTEST_PLUGINS"]


def _create_file() -> Path | None:
    """Create the file that makes Bazel fail a test when it is left behind."""
    name = os.environ.pop("TEST_PREMATURE_EXIT_FILE", "")
    if not name:
        return None
    file = Path(name)
    file.touch()
    return file


_keep_from_children()
_FILE = _create_file()


@_hookimpl(tryfirst=True)
def pytest_sessionfinish(session: _Session) -> None:
    """Remove the file, and fail a session that ends with status 0 after a failure."""
    if _FILE:
        _FILE.unlink(missing_ok=True)
    if session.testsfailed and session.exitstatus == 0:
        session.exitstatus = 1
