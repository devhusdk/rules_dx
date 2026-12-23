import docopt

if __name__ == "__main__":
    assert docopt.docopt("Usage: prog <name>", ["world"])["<name>"] == "world"
