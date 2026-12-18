"""The runfiles lookup of the js_binary launcher as a program of its own."""

load("@aspect_rules_js//js/private:bash.bzl", "BASH_INITIALIZE_RUNFILES")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_shell//shell:sh_binary.bzl", "sh_binary")

visibility(["//..."])

_HEAD = """#!/usr/bin/env bash
set -o errexit -o nounset -o pipefail
PATH="${BASH%/*}:$PATH"
log_fatal() { printf '%s\\n' "$1" >&2; }
export RUNFILES_MANIFEST_FILE="$1"
shift
unset TEST_SRCDIR RUNFILES_DIR
"""

_TAIL = """
printf '%s\\n' "$RUNFILES"
for key in "$@"; do
  cat "$RUNFILES/$key"
done
"""

def js_runfiles_probe(name):
    """Declares a program that prints the runfiles root for the manifest $1, then each runfile named after it."""
    write_file(
        name = name + "_script",
        testonly = True,
        out = name + ".sh",
        content = [_HEAD + BASH_INITIALIZE_RUNFILES + _TAIL],
        is_executable = True,
        newline = "unix",
    )
    sh_binary(
        name = name,
        testonly = True,
        srcs = [name + ".sh"],
    )
