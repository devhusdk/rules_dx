"""Python imports the standard library from the bytecode in its repository."""

import importlib
import importlib.util
import json
import json.decoder
import sys
import traceback
from pathlib import Path

UNLOADED = ("mailbox", "plistlib", "wave", "xmlrpc.client")
CHECKED = ("argparse", "email.message", "json.decoder", "typing")
UNCHECKED_HASH = 1


def check_imports_compile_nothing() -> None:
    """Import modules and check that no source file of theirs is compiled."""
    compiled: list[str] = []

    def record(event: str, args: tuple[object, ...]) -> None:
        if event == "compile" and str(args[1]).endswith(".py"):
            compiled.append(str(args[1]))

    assert sys.modules.keys().isdisjoint(UNLOADED)
    sys.addaudithook(record)
    for name in UNLOADED:
        importlib.import_module(name)
    assert compiled == []


def check_bytecode_matches_source() -> None:
    """Check that the bytecode is unchecked-hash bytecode of the source beside it."""
    for name in CHECKED:
        spec = importlib.util.find_spec(name)
        assert spec is not None
        assert spec.cached is not None
        assert spec.origin is not None
        bytecode = Path(spec.cached).read_bytes()
        assert bytecode[:4] == importlib.util.MAGIC_NUMBER, name
        assert int.from_bytes(bytecode[4:8], "little") == UNCHECKED_HASH, name
        source_hash = importlib.util.source_hash(Path(spec.origin).read_bytes())
        assert bytecode[8:16] == source_hash, name


def check_tracebacks_name_the_source() -> None:
    """Check that a frame of a standard library function names a file that exists."""
    frames = traceback.StackSummary()
    try:
        json.loads("{")
    except json.JSONDecodeError as error:
        frames = traceback.extract_tb(error.__traceback__)
    assert frames
    assert Path(frames[-1].filename).samefile(json.decoder.__file__)
    assert frames[-1].line != ""


if __name__ == "__main__":
    check_imports_compile_nothing()
    check_bytecode_matches_source()
    check_tracebacks_name_the_source()
