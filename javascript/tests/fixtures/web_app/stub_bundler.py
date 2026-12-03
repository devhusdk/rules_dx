# Copyright 2026 devhusdk
"""Stands in for an established JavaScript bundler in web bundle tests."""

import argparse
import json
import sys
from collections.abc import Sequence
from pathlib import Path


def _fail(message: str) -> None:
    """Report one stub bundler error on stderr."""
    sys.stderr.write(f"stub-bundler: error: {message}\n")


def parse_args(argv: Sequence[str]) -> argparse.Namespace:
    """Parse one stub bundler invocation."""
    parser = argparse.ArgumentParser(prog="stub-bundler")
    parser.add_argument("--entry")
    parser.add_argument("--index")
    parser.add_argument("--wasm")
    parser.add_argument("--config")
    parser.add_argument("--out")
    parser.add_argument("--define", action="append", default=[])
    parser.add_argument("--minify", action="store_true")
    parser.add_argument("--fail", action="store_true")
    return parser.parse_args(argv)


def run(argv: Sequence[str] | None = None) -> int:
    """Bundle one entry module, returning the process exit code."""
    args = parse_args(sys.argv[1:] if argv is None else argv)
    if args.fail:
        _fail("requested failure")
        return 1
    for key in ("entry", "index", "wasm", "out"):
        if getattr(args, key) is None:
            _fail("missing " + key)
            return 2
    entry, index, wasm, out = (
        Path(p) for p in (args.entry, args.index, args.wasm, args.out)
    )
    for path in (entry, index, wasm):
        if not path.is_file():
            _fail(f"no file {path}")
            return 2
    config_text = None
    if args.config is not None:
        config = Path(args.config)
        if not config.is_file():
            _fail(f"no file {config}")
            return 2
        config_text = config.read_text(encoding="utf-8")
    out.mkdir(parents=True, exist_ok=True)
    banner = "/* stub bundle defines=" + ",".join(args.define)
    banner += " minify=" + str(args.minify).lower() + " */\n"
    entry_text = entry.read_text(encoding="utf-8")
    (out / entry.name).write_text(banner + entry_text, encoding="utf-8")
    (out / "index.html").write_text(index.read_text(encoding="utf-8"), encoding="utf-8")
    (out / wasm.name).write_bytes(wasm.read_bytes())
    meta = {"config": config_text, "defines": args.define, "minify": args.minify}
    meta_text = json.dumps(meta, indent=2, sort_keys=True) + "\n"
    (out / "meta.json").write_text(meta_text, encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(run())
