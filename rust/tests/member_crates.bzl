"""The label of a crate that a workspace member depends on, for tests that must follow a version update."""

visibility("//rust/tests/...")

def member_crate(crates, name):
    """Returns the label in crates, a member's all_crate_deps result, of the crate called name."""
    [label] = [crate for crate in crates if str(crate).rpartition("/")[2].rpartition("-")[0] == name]
    return label
