#!/usr/bin/env bash
set -uxo pipefail
ldd --version | head -1
uname -m
apt-get -qq update >/dev/null && apt-get -qq install -y git ca-certificates >/dev/null
export PATH="/probe/bin:$PATH" HOME=/probe/home
mkdir -p "$HOME" /probe/ws && cd /probe/ws
dx init --apply . | tail -3
printf 'local_path_override(\n    module_name = "rules_dx",\n    path = "/rules_dx",\n)\n' >>MODULE.bazel
dx init --apply . | tail -5
cat MODULE.bazel
mkdir -p hello/tests adder/tests
printf '"""Greeting helper."""\n\n\ndef greet(name: str) -> str:\n    """Return a greeting for name."""\n    return f"Hello, {name}!"\n' >hello/hello.py
printf '"""Tests for the greeting helper."""\n\nimport unittest\n\nfrom hello import greet\n\n\nclass GreetTest(unittest.TestCase):\n    """Greeting cases."""\n\n    def test_greet(self) -> None:\n        """Greet the world."""\n        assert greet("world") == "Hello, world!"\n\n\nif __name__ == "__main__":\n    unittest.main()\n' >hello/tests/test_hello.py
printf '#pragma once\n\nint Add(int left, int right);\n' >adder/adder.h
printf '#include "adder/adder.h"\n\nint Add(int left, int right) { return left + right; }\n' >adder/adder.cc
printf '#include "adder/adder.h"\n\nint main() { return Add(2, 3) == 5 ? 0 : 1; }\n' >adder/adder_test.cc
run() {
  "$@" >/tmp/out 2>/tmp/err
  echo "== $* exit $?"
  grep -aE '"severity":"(warning|error)"' /tmp/out | cut -c1-500 | head -20
  tail -5 /tmp/out | cut -c1-600
  grep -aE "GLIBC|^ERROR|rror:|Executed" /tmp/err | head -20 | cut -c1-500
}
run dx generate --apply --output=json
run dx check --apply --output=json //...
run dx check --output=json //...
cat hello/BUILD.bazel adder/BUILD.bazel
