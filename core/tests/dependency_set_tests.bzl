"""Analysis checks of the targets `dx_dependency_set` declares."""

load("//cli/launcher:defs_tests.bzl", "dx_subcommand_test")
load("//core:dependency_set.bzl", "dx_dependency_set")

visibility("private")

def dependency_set_tests(name):
    """Checks that each target of a dependency set runs its dx command on that set."""
    subject = name + "_subject"
    dx_dependency_set(name = subject)
    tests = []
    for subcommand in ["license", "security", "update"]:
        tests.append(name + "_" + subcommand + "_test")
        dx_subcommand_test(
            name = tests[-1],
            size = "small",
            target_under_test = ":" + subject + "." + subcommand,
            subcommand = subcommand,
            extra_lines = ["arg=" + subject],
        )
    native.test_suite(
        name = name,
        tests = tests,
    )
