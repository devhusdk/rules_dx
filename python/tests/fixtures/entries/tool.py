# Copyright 2026 devhusdk
"""Binary whose main comes from the target name."""

import sys

import tool_util

if __name__ == "__main__":
    sys.stdout.write(tool_util.greeting() + "\n")
