"""Action lookups shared by Starlark analysis tests."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

def actions_with_mnemonic(env, mnemonic):
    """Returns the actions of the target under test with the given mnemonic."""
    return [a for a in analysistest.target_actions(env) if a.mnemonic == mnemonic]

def single_action(env, mnemonic):
    """Asserts exactly one action has the mnemonic and returns it, or None."""
    found = actions_with_mnemonic(env, mnemonic)
    asserts.equals(env, 1, len(found), "expected one %s action, got %s" % (mnemonic, [a.mnemonic for a in analysistest.target_actions(env)]))
    return found[0] if len(found) == 1 else None

def launch_descriptor_lines(env):
    """Returns the lines of the last `.launch` descriptor the target writes, or an empty list."""
    lines = []
    for action in analysistest.target_actions(env):
        if any([output.basename.endswith(".launch") for output in action.outputs.to_list()]):
            lines = action.content.splitlines()
    return lines

def file_writes_named(env, suffix):
    """Returns the FileWrite actions whose first output basename ends with the suffix."""
    return [a for a in actions_with_mnemonic(env, "FileWrite") if a.outputs.to_list()[0].basename.endswith(suffix)]

def sole_file_write(env):
    """Returns the content of the single FileWrite action, or an empty string."""
    action = single_action(env, "FileWrite")
    return action.content if action else ""
