"""Writes sys.stdlib_module_names to the file named by the first argument, one name per line."""

import sys
from pathlib import Path


def main(out: str) -> None:
    """Write the sorted module names to out."""
    text = "".join(name + "\n" for name in sorted(sys.stdlib_module_names))
    Path(out).write_text(text, encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main(sys.argv[1])
