"""Stands in for a protoc that a consumer picks: writes stubs that name it."""

import sys
from pathlib import Path


def expand(arg: str) -> list[str]:
    """Return the arguments that arg holds, reading a parameter file."""
    return Path(arg[1:]).read_text().splitlines() if arg.startswith("@") else [arg]


args = [part for arg in sys.argv[1:] for part in expand(arg)]
flag = "--grpc_python_out="
out = next(Path(arg.removeprefix(flag)) for arg in args if arg.startswith(flag))
for proto in args:
    if proto.endswith(".proto"):
        stub = out / (proto.removesuffix(".proto") + "_pb2_grpc.py")
        stub.write_text('PROTOC = "chosen"\n')
