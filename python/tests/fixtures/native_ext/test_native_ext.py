"""Checks the native extensions load, relocate and fail clearly without helpers."""

import importlib
import importlib.machinery
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from collections.abc import Callable
from pathlib import Path
from typing import cast

import dxlinked
import dxnative
import dxplain
from python.runfiles import Runfiles

LINKED_ADD_RESULT = 5
C_ANSWER = 42
BEYOND_C_INT = 2**31
WINDOWS = sys.platform == "win32"
CRT_DLLS = ("msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll")


def clean_env() -> dict[str, str]:
    """Return the minimal environment for the child interpreter."""
    if WINDOWS:
        return {"SYSTEMROOT": os.environ["SYSTEMROOT"], "PATH": ""}
    return {}


def interpreter() -> str:
    """Return the interpreter that runs outside the venv."""
    if WINDOWS:
        return str(Path(sys.base_exec_prefix) / "python.exe")
    return sys.executable


def raised(call: Callable[[], object]) -> type[Exception] | None:
    """Return the type of the TypeError or OverflowError the call raises, or None."""
    try:
        call()
    except (TypeError, OverflowError) as error:
        return type(error)
    return None


def crt_dlls() -> dict[str, str]:
    """Return the C runtime DLLs from the runfiles, keyed by lowercase name."""
    runfiles = Runfiles.Create()
    if runfiles is None:
        raise FileNotFoundError("no runfiles directory or manifest")
    found: dict[str, str] = {}
    for path in os.environ["DX_VC_REDIST"].split():
        real = runfiles.Rlocation(path)
        if real is not None and Path(real).name.lower() in CRT_DLLS:
            found[Path(real).name.lower()] = real
    return found


class NativeExtTest(unittest.TestCase):
    """Native extension cases."""

    def test_join(self) -> None:
        """The join extension joins strings."""
        assert dxnative.join(["a", "b", "c"], ", ") == "a, b, c"
        assert dxnative.join([], "-") == ""

    def test_c_extension(self) -> None:
        """An extension written in C loads."""
        assert dxplain.ANSWER == C_ANSWER

    def test_join_rejects_bad_arguments(self) -> None:
        """The join extension raises TypeError for a wrong arity or a non-list."""
        join = cast("Callable[..., object]", dxnative.join)
        assert raised(lambda: join(["a"])) is TypeError
        assert raised(lambda: join(["a"], "-", "+")) is TypeError
        assert raised(lambda: join("ab", "-")) is TypeError

    def test_built_for_running_interpreter(self) -> None:
        """The extension is built for the running interpreter."""
        major, minor, _, _ = dxnative.build_info()
        assert (major, minor) == sys.version_info[:2]
        assert dxnative.__file__.endswith(tuple(importlib.machinery.EXTENSION_SUFFIXES))
        if not WINDOWS:
            assert not sys.base_prefix.startswith("/usr")

    def test_compiler(self) -> None:
        """The extension reports the expected compiler."""
        sys.stdout.write(f"build_info: {dxnative.build_info()}\n")
        assert dxnative.build_info()[2] == os.environ["DX_EXPECTED_COMPILER"]

    def test_relocated_extension_loads(self) -> None:
        """A relocated copy of the extension loads."""
        src = dxnative.__file__
        assert b"execroot" not in Path(src).read_bytes()
        with tempfile.TemporaryDirectory() as tmp:
            shutil.copy(src, tmp)
            if WINDOWS:
                dlls = crt_dlls()
                assert set(dlls) == set(CRT_DLLS)
                for dll in dlls.values():
                    shutil.copy(dll, tmp)
                code = (
                    f"import sys; sys.path.insert(0, {tmp!r}); import dxnative; "
                    "assert dxnative.join(['x', 'y'], '+') == 'x+y'"
                )
            else:
                code = (
                    "import dxnative; assert dxnative.join(['x', 'y'], '+') == 'x+y'; "
                    "maps = open('/proc/self/maps').read(); "
                    "assert 'libstdc++.so' not in maps and 'libc++.so' not in maps"
                )
            result = subprocess.run(
                [interpreter(), "-I", "-c", code],
                env=clean_env(),
                cwd=tmp,
                capture_output=True,
                text=True,
                check=False,
            )
            assert result.returncode == 0, result.stderr

    def test_linked_extension_calls_helper(self) -> None:
        """The linked extension calls its helper library."""
        assert dxlinked.add(2, 3) == LINKED_ADD_RESULT

    def test_linked_extension_rejects_bad_arguments(self) -> None:
        """The linked extension raises for a wrong arity, a non-int or an int beyond C int."""
        add = cast("Callable[..., object]", dxlinked.add)
        assert raised(lambda: add(2)) is TypeError
        assert raised(lambda: add(2, 3, 4)) is TypeError
        assert raised(lambda: add("2", 3)) is TypeError
        assert raised(lambda: add(BEYOND_C_INT, 3)) is OverflowError

    def test_missing_helper_library_fails_clearly(self) -> None:
        """A missing helper library fails with a clear import error."""
        with tempfile.TemporaryDirectory() as tmp:
            copy = shutil.copy(dxlinked.__file__, tmp)
            code = (
                "import importlib.util as u; "
                f"s = u.spec_from_file_location('dxlinked', {copy!r}); "
                "s.loader.exec_module(u.module_from_spec(s))"
            )
            result = subprocess.run(
                [interpreter(), "-I", "-c", code],
                env=clean_env(),
                cwd=tmp,
                capture_output=True,
                text=True,
                check=False,
            )
            assert result.returncode != 0
            assert "ImportError" in result.stderr
            if WINDOWS:
                assert "DLL load failed" in result.stderr
            else:
                assert "dxhelper_shared" in result.stderr


if __name__ == "__main__":
    unittest.main()
