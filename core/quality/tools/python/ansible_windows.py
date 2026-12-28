"""POSIX stand-ins that let ansible-core and ansible-lint run on a Windows host."""

import ctypes
import functools
import locale
import multiprocessing
import os
import subprocess
import sys
import tempfile
import types
import unicodedata
from collections.abc import Callable, Collection, Mapping, Sequence
from typing import Any, Never

POSIX_ID = 1000
UTF8_LOCALE = ("en_US", "UTF-8")

type Forwarded = Any

FCNTL_CONSTANTS = {
    "F_GETFD": 1,
    "F_SETFD": 2,
    "F_GETFL": 3,
    "F_SETFL": 4,
    "FD_CLOEXEC": 1,
    "LOCK_SH": 1,
    "LOCK_EX": 2,
    "LOCK_NB": 4,
    "LOCK_UN": 8,
}


def _fcntl_module() -> types.ModuleType:
    """Return an fcntl stand-in whose calls succeed without effect."""
    module = types.ModuleType("fcntl")
    module.__dict__.update(FCNTL_CONSTANTS)

    def fcntl(fd: object, _cmd: int, _arg: int = 0) -> int:
        if isinstance(fd, int):
            os.fstat(fd)
        return 0

    def flock(_fd: int, _operation: int) -> None:
        """Accept every lock request without locking anything."""

    def ioctl(_fd: int, _request: int, _arg: int = 0, _mutate_flag: int = 1) -> Never:
        msg = "ioctl is not available on Windows"
        raise OSError(msg)

    module.__dict__.update(fcntl=fcntl, flock=flock, lockf=flock, ioctl=ioctl)
    return module


def _termios_module() -> types.ModuleType:
    """Return a termios stand-in whose terminal calls raise its error."""
    module = types.ModuleType("termios")

    class TermiosError(Exception):
        """Raised by every unavailable termios call."""

    def unavailable(*_args: object) -> Never:
        msg = "termios is not available on Windows"
        raise TermiosError(msg)

    def constant(name: str) -> int:
        if name.startswith("_"):
            raise AttributeError(name)
        return 0

    module.__dict__.update(
        error=TermiosError,
        TCSANOW=0,
        TCSADRAIN=1,
        TCSAFLUSH=2,
        tcgetattr=unavailable,
        tcsetattr=unavailable,
        tcflush=unavailable,
        tcgetpgrp=unavailable,
        __getattr__=constant,
    )
    return module


def _pwd_module() -> types.ModuleType:
    """Return a pwd stand-in with no users."""
    module = types.ModuleType("pwd")

    def missing(key: object) -> Never:
        raise KeyError(key)

    module.__dict__.update(getpwuid=missing, getpwnam=missing, getpwall=list)
    return module


def _grp_module() -> types.ModuleType:
    """Return a grp stand-in with no groups."""
    module = types.ModuleType("grp")

    def missing(key: object) -> Never:
        raise KeyError(key)

    module.__dict__.update(getgrgid=missing, getgrnam=missing, getgrall=list)
    return module


def _wcwidth(char: str) -> int:
    """Return the terminal cell width of one character, or -1 for control characters."""
    if char == "\0" or unicodedata.combining(char):
        return 0
    if unicodedata.category(char) in ("Cc", "Cs"):
        return -1
    return 2 if unicodedata.east_asian_width(char) in ("W", "F") else 1


def _wcswidth(text: str, limit: int) -> int:
    """Return the terminal cell width of the first limit characters, or -1."""
    total = 0
    for char in text[:limit]:
        width = _wcwidth(char)
        if width < 0:
            return -1
        total += width
    return total


def _library_loader(original: Callable[..., Any]) -> Callable[..., Any]:
    """Wrap LoadLibrary so a None name yields the wcwidth stand-ins."""

    def load_library(name: str | None, *args: object, **kwargs: object) -> object:
        if name is None:
            return types.SimpleNamespace(wcwidth=_wcwidth, wcswidth=_wcswidth)
        return original(name, *args, **kwargs)

    return load_library


def _spawn_context(original: Callable[..., Any]) -> Callable[..., Any]:
    """Wrap get_context so the unavailable fork method becomes spawn."""

    def get_context(method: str | None = None) -> object:
        return original("spawn" if method == "fork" else method)

    return get_context


def _shim_popen(script: str, names: Collection[str]) -> type[subprocess.Popen[bytes]]:
    """Return a Popen that reroutes the named ansible CLIs through script."""
    base: type[subprocess.Popen[bytes]] = subprocess.Popen

    class ShimPopen(base):
        """Popen that runs shimmed ansible commands through the entry point."""

        def __init__(
            self,
            args: str | bytes | os.PathLike[str] | Sequence[str],
            *rest: Forwarded,
            **kwargs: Forwarded,
        ) -> None:
            """Start the process, rewriting a shimmed command line."""
            command = args
            if isinstance(args, (list, tuple)) and args and args[0] in names:
                command = [
                    sys.executable,
                    script,
                    "--ansible-shim",
                    args[0],
                    *list(args[1:]),
                ]
            super().__init__(command, *rest, **kwargs)

    return ShimPopen


def install(script: str, names: Mapping[str, str]) -> None:
    """Register the POSIX stand-ins and route ansible CLI subprocesses through script.

    Parameters
    ----------
    script : str
        Entry point that executes a shimmed CLI.
    names : Mapping[str, str]
        Shimmed CLI names.

    """
    sys.modules.setdefault("fcntl", _fcntl_module())
    sys.modules.setdefault("termios", _termios_module())
    sys.modules.setdefault("pwd", _pwd_module())
    sys.modules.setdefault("grp", _grp_module())
    for name in ("getuid", "geteuid", "getgid", "getegid"):
        if not hasattr(os, name):
            setattr(os, name, lambda: POSIX_ID)
    locale.__dict__.update(getlocale=lambda _category=None: UTF8_LOCALE)
    ctypes.cdll.__dict__.update(LoadLibrary=_library_loader(ctypes.cdll.LoadLibrary))
    multiprocessing.__dict__.update(
        get_context=_spawn_context(multiprocessing.get_context)
    )
    tempfile.__dict__.update(
        NamedTemporaryFile=functools.partial(
            tempfile.NamedTemporaryFile, delete_on_close=False
        )
    )
    subprocess.__dict__.update(Popen=_shim_popen(script, frozenset(names)))
    os.environ.setdefault("USERNAME", "dx")
    os.environ["PYTHONUTF8"] = "1"
