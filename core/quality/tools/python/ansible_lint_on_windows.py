"""Runs the ansible-lint tool on Linux with the parts of Windows that it can notice.

Paths have a drive and backslashes, POSIX-only modules and functions are absent, text
without an encoding is cp1252, written lines end in CRLF, programs need a PATHEXT ending, and an open temporary
file cannot be opened again.
"""

import asyncio
import concurrent.futures
import contextlib
import ctypes.util
import functools
import gc
import getpass
import importlib.machinery
import importlib.util
import inspect
import io
import locale
import multiprocessing
import ntpath
import os
import pathlib
import select
import signal
import site
import socket
import stat
import subprocess
import sys
import sysconfig
import threading
import types
import uuid
from collections.abc import Callable, Iterator, Sequence
from typing import Any, Never, Self

type Dynamic = Any

CHOOSES_SYSTEM_ON_IMPORT = (asyncio, concurrent.futures, getpass, site, sysconfig, uuid)
DRIVE = "C:"
ENCODING = "utf-8" if sys.flags.utf8_mode else "cp1252"
LOCALE = ("English_United States", "1252")
PATHS = ("PYTHONPATH", "RUNFILES_DIR", "RUNFILES_MANIFEST_FILE", "TMPDIR")
PROGRAM_ENDINGS = ".COM;.EXE;.BAT;.CMD"
RELOADED = ("fnmatch", "glob", "inspect", "linecache", "pathlib", "random", "shutil")
ONE_PATH = (
    "access",
    "chdir",
    "chmod",
    "listdir",
    "lstat",
    "mkdir",
    "open",
    "remove",
    "rmdir",
    "stat",
    "truncate",
    "unlink",
    "utime",
)
TWO_PATHS = ("link", "rename", "replace", "symlink")
POSIX_MODULES = frozenset(
    {
        "_curses",
        "crypt",
        "curses",
        "fcntl",
        "grp",
        "pty",
        "pwd",
        "readline",
        "resource",
        "syslog",
        "termios",
    }
)
WINDOWS_SIGNALS = frozenset({"SIGABRT", "SIGFPE", "SIGILL", "SIGINT", "SIGSEGV"})
WINDOWS_SIGNALS |= {"SIGTERM", "SIG_DFL", "SIG_IGN"}
POSIX_OS_NAMES = frozenset(
    {
        "O_CLOEXEC",
        "O_DIRECTORY",
        "O_NOFOLLOW",
        "O_NONBLOCK",
        "WNOHANG",
        "chown",
        "fchmod",
        "fchown",
        "fork",
        "forkpty",
        "getegid",
        "geteuid",
        "getgid",
        "getgroups",
        "getloadavg",
        "getpgid",
        "getpgrp",
        "getsid",
        "getuid",
        "killpg",
        "lchown",
        "mkfifo",
        "openpty",
        "posix_spawn",
        "register_at_fork",
        "sched_getaffinity",
        "setpgid",
        "setsid",
        "statvfs",
        "sysconf",
        "tcgetpgrp",
        "ttyname",
        "uname",
        "wait3",
        "wait4",
    }
)


def linux_path(path: Dynamic) -> Dynamic:
    """Return the Linux path that a Windows path stands for."""
    path = path if isinstance(path, int) else os.fspath(path)
    if isinstance(path, str):
        return path.removeprefix(DRIVE).replace("\\", "/")
    if isinstance(path, bytes):
        return path.removeprefix(DRIVE.encode()).replace(b"\\", b"/")
    return path


def windows_path(path: str) -> str:
    """Return the Windows path for an absolute Linux path, and other text as it is."""
    return DRIVE + path.replace("/", "\\") if path.startswith("/") else path


def windows_paths(paths: str) -> str:
    """Return the Windows path list for a list of absolute Linux paths."""
    if not paths.startswith("/"):
        return paths
    return ";".join(map(windows_path, paths.split(":")))


class Entry:
    """A directory entry with a Windows path."""

    def __init__(self, entry: os.DirEntry[Dynamic], top: Dynamic) -> None:
        """Keep the entry found in the directory top."""
        self.entry = entry
        self.path = ntpath.join(top, entry.name)

    def __fspath__(self) -> Dynamic:
        """Return the path."""
        return self.path

    def __getattr__(self, name: str) -> Dynamic:
        """Return any other attribute of the entry."""
        return getattr(self.entry, name)


class Scan:
    """The entries of a directory, for os.scandir."""

    def __init__(self, scandir: Dynamic, top: Dynamic = ".") -> None:
        """Start to read the directory top."""
        self.top = os.fspath(top)
        self.entries = scandir(linux_path(top))

    def __enter__(self) -> Self:
        """Return the entries."""
        return self

    def __exit__(self, *_error: object) -> None:
        """Close the directory."""
        self.close()

    def __iter__(self) -> Iterator[Entry]:
        """Go through the entries."""
        return self

    def __next__(self) -> Entry:
        """Return the next entry."""
        return Entry(next(self.entries), self.top)

    def close(self) -> None:
        """Close the directory."""
        self.entries.close()


class SourceFile(io.FileIO):
    """A file that is opened by its Windows path."""

    def __init__(self, path: str, mode: str = "r") -> None:
        """Open the file."""
        super().__init__(linux_path(path), mode)


class MissingModules:
    """Finder that has none of the POSIX modules."""

    @staticmethod
    def find_spec(name: str, *_place: object) -> None:
        """Raise for a POSIX module and leave the others to the next finder."""
        if name in POSIX_MODULES:
            msg = f"No module named {name!r}"
            raise ModuleNotFoundError(msg, name=name)


def file_functions() -> dict[str, Dynamic]:
    """Return the functions of os that take a file, a path or a pipe, as on Windows."""

    def one(function: Callable[..., Dynamic]) -> Callable[..., Dynamic]:
        return lambda path=".", *args, **options: function(
            linux_path(path), *args, **options
        )

    def two(function: Callable[..., Dynamic]) -> Callable[..., Dynamic]:
        return lambda source, target, **options: function(
            linux_path(source), linux_path(target), **options
        )

    getcwd, readlink = os.getcwd, os.readlink
    fstat, get_blocking = os.fstat, os.get_blocking

    def get_pipe_blocking(descriptor: int) -> bool:
        if not stat.S_ISFIFO(fstat(descriptor).st_mode):
            raise OSError(22, "The parameter is incorrect")
        return get_blocking(descriptor)

    return {
        **{name: one(getattr(os, name)) for name in ONE_PATH},
        **{name: two(getattr(os, name)) for name in TWO_PATHS},
        "get_blocking": get_pipe_blocking,
        "getcwd": lambda: windows_path(getcwd()),
        "getcwdb": lambda: windows_path(getcwd()).encode(),
        "readlink": lambda path: windows_path(readlink(linux_path(path))),
        "scandir": functools.partial(Scan, os.scandir),
    }


def change_os(functions: dict[str, Dynamic]) -> None:
    """Give os the paths of Windows and take what Windows does not have."""
    for name in ("supports_dir_fd", "supports_fd", "supports_follow_symlinks"):
        functions[name] = set()
    os.__dict__.update(
        functions, altsep="/", name="nt", path=ntpath, pathsep=";", sep="\\"
    )
    os.__dict__.update(O_TEMPORARY=0)
    sys.modules["os.path"] = ntpath
    for name in POSIX_OS_NAMES:
        os.__dict__.pop(name, None)
    for name in [name for name in vars(signal) if name.startswith("SIG")]:
        if name not in WINDOWS_SIGNALS:
            del signal.__dict__[name]
    del signal.alarm, signal.setitimer, select.poll, socket.AF_UNIX


def resolve_links() -> None:
    """Let ntpath.realpath resolve links, which it does not do on Linux."""
    spec: Dynamic = importlib.machinery.PathFinder.find_spec("posixpath")
    linux = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(linux)
    linux.__dict__.update(os=types.SimpleNamespace(**vars(os)))

    def realpath(path: Dynamic, **options: Dynamic) -> Dynamic:
        resolved = vars(linux)["realpath"](linux_path(path), **options)
        if isinstance(resolved, bytes):
            return windows_path(resolved.decode()).encode()
        return windows_path(resolved)

    ntpath.__dict__.update(realpath=realpath)


def change_open() -> None:
    """Let open take Windows paths and read text as cp1252 by default."""
    linux_open: Dynamic = io.open
    signature = inspect.signature(linux_open)

    def windows_open(
        file: Dynamic, mode: str = "r", *args: Dynamic, **options: Dynamic
    ) -> Dynamic:
        call = signature.bind(linux_path(file), mode, *args, **options)
        call.apply_defaults()
        given = call.arguments
        if "b" not in mode and given["encoding"] in {None, "locale"}:
            given["encoding"] = ENCODING
        if "b" not in mode and "r" not in mode and given["newline"] is None:
            given["newline"] = "\r\n"
        opened = linux_open(*call.args)
        if not isinstance(file, int):
            buffer = getattr(opened, "buffer", opened)
            raw: Dynamic = getattr(buffer, "raw", buffer)
            raw.name = os.fspath(file)
        return opened

    for module in ("_io", "builtins", "io"):
        importlib.import_module(module).__dict__.update(open=windows_open)


def change_imports(functions: dict[str, Dynamic]) -> None:
    """Let modules be found by Windows paths, without the POSIX ones."""
    system: Dynamic = importlib.import_module("_frozen_importlib_external")
    linux_io, linux_imp = vars(io), vars(system)["_imp"]

    def create_dynamic(spec: Dynamic, *args: Dynamic) -> Dynamic:
        origin = linux_path(spec.origin)
        spec = types.SimpleNamespace(name=spec.name, origin=origin)
        return linux_imp.create_dynamic(spec, *args)

    system.__dict__.update(
        _imp=types.SimpleNamespace(
            **{**vars(linux_imp), "create_dynamic": create_dynamic}
        ),
        _io=types.SimpleNamespace(
            **{
                **linux_io,
                "FileIO": SourceFile,
                "open_code": SourceFile,
            }
        ),
        _os=types.SimpleNamespace(**{**vars(system)["_os"].__dict__, **functions}),
        _path_isabs=ntpath.isabs,
        _path_join=ntpath.join,
        _path_split=ntpath.split,
        path_sep="\\",
        path_separators="\\/",
    )
    for name in (*POSIX_MODULES, *RELOADED):
        sys.modules.pop(name, None)
    sys.meta_path.insert(0, MissingModules)
    sys.modules["nt"] = types.ModuleType("nt")
    listed = os.environ.get("PYTHONPATH", "").split(os.pathsep)
    linux = [path for path in sys.path if path.startswith("/")]
    sys.path[:] = [*filter(None, listed), *map(windows_path, linux)]
    sys.path_importer_cache.clear()


def change_locks() -> None:
    """Take the method from locks that only a Python with fork has."""
    for lock in (threading.Lock(), threading.RLock()):
        kind = type(lock)
        methods: Dynamic = gc.get_referents(vars(kind))[0]
        del methods["_at_fork_reinit"]
        ctypes.pythonapi.PyType_Modified(ctypes.py_object(kind))


def change_libraries() -> None:
    """Let ctypes find no C library by name."""
    vars(ctypes)["_os"] = types.SimpleNamespace(name="posix", fspath=os.fspath)
    vars(ctypes.util).update(find_library=lambda _name: None)


def change_processes() -> None:
    """Start only this Python, and without the options that Windows refuses."""
    linux_popen: Dynamic = subprocess.Popen
    get_context = multiprocessing.get_context

    class WindowsPopen(linux_popen):
        """Popen that finds a program the way Windows does."""

        def __init__(
            self, args: Sequence[str], *rest: Dynamic, **options: Dynamic
        ) -> None:
            """Start the process."""
            if args[0] != sys.executable:
                msg = "The system cannot find the file specified"
                raise FileNotFoundError(2, msg, args[0])
            if options.get("preexec_fn"):
                msg = "preexec_fn is not supported on Windows platforms"
                raise ValueError(msg)
            if options.get("text") or options.get("universal_newlines"):
                options["encoding"] = options.get("encoding") or ENCODING
            if options.get("cwd"):
                options["cwd"] = linux_path(options["cwd"])
            command = [linux_path(args[0]), linux_path(args[1]), *args[2:]]
            super().__init__(command, *rest, **options)

    def windows_context(method: str | None = None) -> object:
        if method not in {None, "spawn"}:
            msg = f"cannot find context for {method!r}"
            raise ValueError(msg)
        return get_context("spawn")

    subprocess.__dict__.update(Popen=WindowsPopen)
    multiprocessing.__dict__.update(get_context=windows_context)


def which(program: str, _mode: int = 0, path: str | None = None) -> str | None:
    """Return the file of a program, whose name needs an ending in PATHEXT."""
    endings = os.environ.get("PATHEXT", PROGRAM_ENDINGS).lower().split(";")
    given = program.lower().endswith(tuple(endings))
    for directory in (path or os.environ.get("PATH", "")).split(os.pathsep):
        for ending in ["", *endings] if given else endings:
            file = ntpath.join(directory, program + ending)
            if ntpath.isfile(file):
                return file
    return None


def change_library() -> None:
    """Give the standard library the program search, locale and files of Windows."""
    importlib.import_module("shutil").__dict__.update(which=which)
    sys.modules.pop("tempfile", None)
    tempfile: Dynamic = importlib.import_module("tempfile")
    create = tempfile.NamedTemporaryFile

    def locked(*args: Dynamic, **options: Dynamic) -> Dynamic:
        file = create(*args, **options)
        if options.get("delete", True) and options.get("delete_on_close", True):
            pathlib.Path(file.name).chmod(0)
        return file

    tempfile.NamedTemporaryFile = locked
    locale.__dict__.update(
        getencoding=lambda: ENCODING,
        getlocale=lambda _category=None: LOCALE,
        getpreferredencoding=lambda _set=True: ENCODING,
    )
    for stream in (sys.stdout, sys.stderr):
        if isinstance(stream, io.TextIOWrapper):
            stream.reconfigure(encoding=ENCODING)


def change_arguments() -> None:
    """Turn the paths that the test passes into Windows paths.

    The first process gets only the variables that a quality action on Windows sets.
    """
    sys.argv[1:] = map(windows_paths, sys.argv[1:])
    sys.executable = windows_path(sys.executable)
    environ = os.environ
    if "SYSTEMROOT" in environ:
        return
    given = {name: environ[name] for name in PATHS if name in environ}
    environ.clear()
    environ.update({name: windows_paths(paths) for name, paths in given.items()})
    environ.update(
        LANG="C.UTF-8",
        SYSTEMROOT="C:\\Windows",
        TEMP=environ["TMPDIR"],
        TMP=environ["TMPDIR"],
    )


def main() -> Never:
    """Run the tool."""
    script = windows_path(str(pathlib.Path(__file__).absolute()))
    change_arguments()
    functions = file_functions()
    resolve_links()
    change_os(functions)
    change_open()
    change_imports(functions)
    change_locks()
    change_libraries()
    change_processes()
    change_library()
    with contextlib.suppress(ModuleNotFoundError):
        importlib.import_module("sitecustomize")
    sys.path.insert(0, ntpath.dirname(script))
    launcher = importlib.import_module("ansible_lint_main")
    launcher.__dict__.update(SCRIPT=script)
    sys.exit(launcher.main())


if __name__ == "__main__":
    main()
