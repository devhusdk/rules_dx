"""A plain script fails when it leaves out a test that it defines."""

import subprocess
import sys
from pathlib import Path

import pytest

FUNCTION = "def test_a():\n    print('ran')\n"
CASE = "import unittest\nclass ATest(unittest.TestCase):\n    def test_a(self):\n        print('ran')\n"
MAIN = "if __name__ == '__main__':\n    "

NO_TESTS_RAN = 5

RUNS = {
    "no tests": "print('ran')\n",
    "test called in main block": FUNCTION + MAIN + "test_a()\n",
    "test called at module level": FUNCTION + "test_a()\n",
    "test called through a function": FUNCTION
    + "def main():\n    test_a()\n"
    + MAIN
    + "main()\n",
    "test called from a list": FUNCTION + "for test in [test_a]:\n    test()\n",
    "test called from the module namespace": FUNCTION
    + "for name, value in list(globals().items()):\n"
    + "    if name.startswith('test_'):\n        value()\n",
    "test called from its own module object": "import sys\n"
    + FUNCTION
    + "getattr(sys.modules[__name__], 'test_a')()\n",
    "test called by the script's own decorator": "tests = []\n"
    + "def register(test):\n    tests.append(test)\n    return test\n@register\n"
    + FUNCTION
    + "for test in tests:\n    test()\n",
    "test called on one platform": "print('ran')\n"
    + FUNCTION
    + "if not __name__:\n    test_a()\n",
    "test method called": "class TestA:\n    def test_a(self):\n        print('ran')\n"
    + "TestA().test_a()\n",
    "unittest main": CASE + MAIN + "unittest.main()\n",
    "unittest main by another name": CASE
    + "from unittest import main as start\n"
    + MAIN
    + "start()\n",
    "unittest runner": CASE
    + "suite = unittest.defaultTestLoader.loadTestsFromTestCase(ATest)\n"
    + "unittest.TextTestRunner().run(suite)\n",
    "pytest main": "import pytest\n"
    + FUNCTION
    + MAIN
    + "pytest.main(['-s', __file__])\n",
}

LEFT_OUT = {
    "function": (FUNCTION, "test_a"),
    "async function": ("async " + FUNCTION, "test_a"),
    "function in an if": ("if True:\n    def test_a(): pass\n", "test_a"),
    "function that only calls itself": ("def test_a():\n    test_a()\n", "test_a"),
    "function called from a function that never runs": (
        FUNCTION + "def main():\n    test_a()\n",
        "test_a",
    ),
    "function with an imported decorator": (
        "import functools\n@functools.cache\n" + FUNCTION,
        "test_a",
    ),
    "one of two functions": (FUNCTION + "def test_b(): pass\ntest_a()\n", "test_b"),
    "function next to unittest main": (
        CASE + FUNCTION + MAIN + "unittest.main()\n",
        "test_a",
    ),
    "case without unittest main": (CASE, "ATest"),
    "case with a base in the file": (
        "from unittest import TestCase as Case\n"
        + "class Base(Case): pass\nclass ATest(Base): pass\n",
        "ATest",
    ),
    "unittest main that never runs": (
        CASE + "def main():\n    unittest.main()\n",
        "ATest",
    ),
    "pytest class": ("class TestA:\n    def test_a(self): pass\n", "TestA"),
}


def run_plain(script: Path) -> subprocess.CompletedProcess[str]:
    """Run script the way the plain runner does."""
    return subprocess.run(
        [sys.executable, "-B", "-I", "-Werror", "-Xdx_plain_runner", str(script)],
        capture_output=True,
        text=True,
        check=False,
    )


@pytest.mark.parametrize("source", RUNS.values(), ids=RUNS.keys())
def test_script_that_runs_its_tests_passes(tmp_path: Path, source: str) -> None:
    """The script runs and its own exit code counts."""
    script = tmp_path / "script_test.py"
    script.write_text(source, encoding="utf-8")
    result = run_plain(script)
    assert result.returncode == 0, result.stderr
    assert "ran" in result.stdout


@pytest.mark.parametrize(("source", "test"), LEFT_OUT.values(), ids=LEFT_OUT.keys())
def test_script_that_leaves_a_test_out_fails(
    tmp_path: Path, source: str, test: str
) -> None:
    """The script does not start, and the message names the test and the way out."""
    script = tmp_path / "script_test.py"
    script.write_text("print('started')\n" + source, encoding="utf-8")
    result = run_plain(script)
    assert result.returncode == 1
    assert result.stdout == ""
    assert result.stderr.endswith(
        f"{script} defines tests that it never runs: {test}. "
        'Drop runner = "plain" to run them with pytest.\n'
    )


def test_unittest_main_without_a_test_fails(tmp_path: Path) -> None:
    """CPython itself exits with 5 when unittest.main() finds no test."""
    script = tmp_path / "script_test.py"
    script.write_text("import unittest\nunittest.main()\n", encoding="utf-8")
    result = run_plain(script)
    assert result.returncode == NO_TESTS_RAN
    assert "NO TESTS RAN" in result.stderr


@pytest.mark.parametrize("source", [b"def test_a(:\n", b"a = 1\0\n", b"a = '\xff'\n"])
def test_script_that_cannot_be_parsed_fails(tmp_path: Path, source: bytes) -> None:
    """A script the check cannot parse is an error of its own."""
    script = tmp_path / "script_test.py"
    script.write_bytes(source)
    result = run_plain(script)
    assert result.returncode == 1
    assert f"cannot parse {script} to look for tests: " in result.stderr


def test_script_that_cannot_be_read_fails(tmp_path: Path) -> None:
    """A script the check cannot read is an error of its own."""
    script = tmp_path / "missing_test.py"
    result = run_plain(script)
    assert result.returncode == 1
    assert f"cannot read {script} to look for tests: " in result.stderr


def test_other_runs_are_not_checked(tmp_path: Path) -> None:
    """A Python process that the plain runner did not start keeps its tests."""
    script = tmp_path / "script_test.py"
    script.write_text(FUNCTION, encoding="utf-8")
    result = subprocess.run([sys.executable, "-I", str(script)], check=False)
    assert result.returncode == 0
