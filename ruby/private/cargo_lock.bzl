"""Reads the crates that the Cargo.lock of a gem pins."""

visibility(["//ruby/..."])

_CRATES_IO = [
    "registry+https://github.com/rust-lang/crates.io-index",
    "sparse+https://index.crates.io/",
]

def _fields(block):
    fields = {}
    for line in block.split("\n"):
        key, separator, value = line.partition(" = ")
        if separator and value.startswith("\""):
            fields[key] = value.strip("\"")
    return fields

def cargo_crates(cargo_lock):
    """Returns the crates.io crates of a Cargo.lock, and what is wrong with the other packages that have a source."""
    crates = []
    problems = []
    for block in cargo_lock.replace("\r\n", "\n").split("[[package]]\n")[1:]:
        fields = _fields(block)
        if "source" not in fields:
            continue
        if fields["source"] not in _CRATES_IO or "checksum" not in fields:
            problems.append("crate %s %s is not a crates.io crate with a checksum" % (fields["name"], fields["version"]))
            continue
        crates.append(struct(name = fields["name"], version = fields["version"], sha256 = fields["checksum"]))
    return struct(crates = crates, problems = problems)
