"""Stands in for a bundled tool: writes the text of the module beside it to argv[1]."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).absolute().parent))

from hello_text import TEXT

if __name__ == "__main__":
    with Path(sys.argv[1]).open("w", newline="\n") as out:
        out.write(TEXT)
