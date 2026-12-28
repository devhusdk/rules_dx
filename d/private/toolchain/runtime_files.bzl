"""The files every LDC release gives its runtime target."""

visibility(["//d/private/toolchain"])

LDC_RUNTIME_FILES = ["LICENSE"]

LDC_RUNTIME_GLOBS = ["etc/ldc2.conf/**", "import/**"]
