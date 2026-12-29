"""python_test startup: the pytest plugin that notices an early exit, a check that a plain script runs its tests, temp files under TEST_TMPDIR, real paths inside the runfiles, and LCOV line coverage under `bazel coverage`."""

import atexit
import importlib
import os
import sys
import threading
from collections.abc import Callable
from pathlib import Path
from types import FrameType

import dx_runfiles_paths
import rules_py_launcher_env

_PYTEST_RUNNER_OPTION = "-Xdx_pytest_runner"
_PLAIN_RUNNER_OPTION = "-Xdx_plain_runner"

type _Hits = dict[str, dict[int, int]]
type _Trace = Callable[[FrameType, str, object], _Trace | None]


def _manifest(path: str) -> list[str]:
    """Return the Python sources listed in the coverage manifest at path."""
    return [
        line.strip().replace("\\", "/")
        for line in Path(path).read_text(encoding="utf-8").split("\n")
        if line.strip().endswith(".py")
    ]


def _executable_lines(path: str) -> set[int]:
    """Return the line numbers of path that hold executable code."""
    top = compile(Path(path).read_bytes(), path, "exec")
    lines = set()
    pending = [top]
    while pending:
        code = pending.pop()
        lines.update(
            line for _, _, line in code.co_lines() if line is not None and line > 0
        )
        pending.extend(const for const in code.co_consts if hasattr(const, "co_lines"))
    return lines


def _installed(normal: str) -> bool:
    """Return whether the file belongs to the interpreter or to an installed package."""
    interpreter = (sys.base_prefix, sys.base_exec_prefix)
    return "/site-packages/" in normal or normal.startswith(
        tuple(prefix.replace("\\", "/").rstrip("/") + "/" for prefix in interpreter)
    )


def _owner_finder(sources: list[str]) -> Callable[[str], str]:
    """Return a cached lookup from a filename to its manifest source, or empty."""
    decided: dict[str, str] = {}

    def owner(filename: str) -> str:
        known = decided.get(filename)
        if known is None:
            normal = filename.replace("\\", "/")
            candidates = [] if _installed(normal) else sources
            known = max(
                (s for s in candidates if normal.endswith("/" + s) or normal == s),
                key=len,
                default="",
            )
            decided[filename] = known
        return known

    return owner


def _make_tracer(owner: Callable[[str], str], hits: _Hits) -> _Trace:
    """Return a trace function counting line hits for files owned by the manifest."""

    def local(frame: FrameType, event: str, _arg: object) -> _Trace | None:
        if event == "line":
            counts = hits[frame.f_code.co_filename]
            counts[frame.f_lineno] = counts.get(frame.f_lineno, 0) + 1
        return local

    def tracer(frame: FrameType, _event: str, _arg: object) -> _Trace | None:
        filename = frame.f_code.co_filename
        if not filename.endswith(".py") or not owner(filename):
            return None
        counts = hits.setdefault(filename, {})
        counts[frame.f_lineno] = counts.get(frame.f_lineno, 0) + 1
        return local

    return tracer


def _make_writer(
    owner: Callable[[str], str], hits: _Hits, directory: str
) -> Callable[[], None]:
    """Return the exit hook that writes the LCOV records for hits to a file of this process in directory."""

    def write() -> None:
        sys.settrace(None)
        threading.settrace(None)
        records = []
        for filename, counts in sorted(hits.items()):
            records.append("SF:" + owner(filename))
            records.extend(
                f"DA:{line},{counts.get(line, 0)}"
                for line in sorted(_executable_lines(filename))
            )
            records.append("end_of_record")
        report = Path(directory) / f"python.{os.getpid()}.dat"
        report.write_text("\n".join(records) + "\n", encoding="utf-8")

    return write


def _unrun_tests_error(script: str) -> str:
    """Return why script fails as the main file of the plain runner, or empty."""
    finder = importlib.import_module("dx_script_tests")
    try:
        unrun = finder.unrun_tests(Path(script).read_bytes())
    except OSError as error:
        return f"cannot read {script} to look for tests: {error}"
    except (SyntaxError, ValueError, MemoryError, RecursionError) as error:
        return f"cannot parse {script} to look for tests: {error}"
    if not unrun:
        return ""
    return (
        f"{script} defines tests that it never runs: {', '.join(unrun)}. "
        'Drop runner = "plain" to run them with pytest.'
    )


def _check_plain_script() -> None:
    """End the process when the plain runner starts a script that leaves its tests out."""
    if _PLAIN_RUNNER_OPTION not in sys.orig_argv:
        return
    script = sys.orig_argv[sys.orig_argv.index(_PLAIN_RUNNER_OPTION) + 1]
    error = _unrun_tests_error(script)
    if error:
        sys.stderr.write(f"{os.environ.get('TEST_TARGET', 'python_test')}: {error}\n")
        sys.stderr.flush()
        os._exit(1)


def _load_exit_plugin() -> None:
    """Make pytest load the plugin that notices an early exit."""
    if _PYTEST_RUNNER_OPTION in sys.orig_argv:
        plugins = os.environ.get("PYTEST_PLUGINS", "")
        os.environ["PYTEST_PLUGINS"] = ",".join(
            name for name in ("dx_pytest_exit", plugins) if name
        )


def _install() -> None:
    """Start tracing when the coverage environment is set up."""
    manifest = os.environ.get("COVERAGE_MANIFEST", "")
    directory = os.environ.get("COVERAGE_DIR", "")
    if not manifest or not directory or not Path(manifest).is_file():
        return
    sources = _manifest(manifest)
    if not sources:
        return
    hits: _Hits = {}
    owner = _owner_finder(sources)
    tracer = _make_tracer(owner, hits)
    atexit.register(_make_writer(owner, hits, directory))
    threading.settrace(tracer)
    sys.settrace(tracer)


_check_plain_script()
_load_exit_plugin()
rules_py_launcher_env.set_test_tmpdir()
_install()
dx_runfiles_paths.install()
