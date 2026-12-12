"""The grpcio-tools spawn patch applies to the sdist and hooks call when it exists."""

import importlib.util
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import types
from collections.abc import Callable
from pathlib import Path


def recorder(name: str, log: list[str]) -> Callable[..., None]:
    """Return a compiler method that appends its name and arguments to a log.

    Parameters
    ----------
    name
        The method name to record.
    log
        The list the calls are appended to.

    Returns
    -------
    Callable[..., None]
        The method.

    """

    def method(self: object, command: list[str], **kwargs: object) -> None:
        log.append(f"{name}:{type(self).__name__}:{command[0]}:{len(kwargs)}")

    return method


def compiler_class(methods: tuple[str, ...], log: list[str]) -> type:
    """Return a stand-in for `distutils.ccompiler.CCompiler` with the given methods."""
    return type("Compiler", (), {name: recorder(name, log) for name in methods})


def patched_module(
    sdist: Path, patch: Path, root: Path, compiler: type
) -> types.ModuleType:
    """Apply the patch to the sdist's spawn module and import it against a compiler.

    Parameters
    ----------
    sdist
        The grpcio-tools source archive.
    patch
        The patch file to apply with `patch -p1`.
    root
        A scratch directory to unpack into.
    compiler
        The class that stands in for `distutils.ccompiler.CCompiler`.

    Returns
    -------
    types.ModuleType
        The patched `_spawn_patch` module.

    """
    patch_tool = shutil.which("patch")
    if patch_tool is None:
        sys.exit("patch is not on PATH")
    with tarfile.open(sdist) as tar:
        tar.extract(
            next(m for m in tar if m.name.endswith("/_spawn_patch.py")),
            root,
            filter="data",
        )
    source = next(root.glob("*/_spawn_patch.py")).parent
    subprocess.run(
        [patch_tool, "--no-backup-if-mismatch", "-p1", "-i", str(patch)],
        cwd=source,
        check=True,
    )
    ccompiler = types.ModuleType("distutils.ccompiler")
    vars(ccompiler)["CCompiler"] = compiler
    distutils = types.ModuleType("distutils")
    vars(distutils)["ccompiler"] = ccompiler
    sys.modules["distutils"] = distutils
    sys.modules["distutils.ccompiler"] = ccompiler
    spec = importlib.util.spec_from_file_location(
        "_spawn_patch", source / "_spawn_patch.py"
    )
    if spec is None or spec.loader is None:
        sys.exit("_spawn_patch.py is not importable")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def check(
    name: str, methods: tuple[str, ...], hooked: str, untouched: tuple[str, ...]
) -> None:
    """Patch a compiler with the given methods and check which one is hooked.

    Parameters
    ----------
    name
        The case name, also its scratch directory.
    methods
        The methods the compiler class has.
    hooked
        The method the patch must replace.
    untouched
        The methods the patch must leave alone.

    """
    sdist = Path(os.environ["SDIST"]).resolve()
    patch = Path(os.environ["PATCH"]).resolve()
    log: list[str] = []
    compiler = compiler_class(methods, log)
    originals = {method: getattr(compiler, method) for method in methods}
    with tempfile.TemporaryDirectory() as tmp:
        module = patched_module(sdist, patch, Path(tmp), compiler)
    module.monkeypatch_spawn()
    if getattr(compiler, hooked) is originals[hooked]:
        sys.exit(f"{name}: {hooked} was not hooked")
    for method in untouched:
        if getattr(compiler, method) is not originals[method]:
            sys.exit(f"{name}: {method} was replaced")
    getattr(compiler(), hooked)(["cc", "-c", "x.c"])
    if log != [f"{hooked}:Compiler:cc:0"]:
        sys.exit(f"{name}: the hooked {hooked} did not reach the original: {log}")


def main() -> None:
    """Check the patch hooks call when it exists and spawn otherwise."""
    check("call", ("spawn", "call"), "call", ("spawn",))
    check("spawn", ("spawn",), "spawn", ())


if __name__ == "__main__":
    main()
