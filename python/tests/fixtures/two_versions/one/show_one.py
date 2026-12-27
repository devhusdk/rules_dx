"""Print the iniconfig release this folder locks."""

import sys
from importlib.metadata import version

import iniconfig

if __name__ == "__main__":
    sys.stdout.write(version(iniconfig.__name__) + "\n")
