"""Imports a package built from a pure Python sdist."""

import docopt

if __name__ == "__main__":
    assert docopt.docopt("Usage: prog <name>", ["world"])["<name>"] == "world"
