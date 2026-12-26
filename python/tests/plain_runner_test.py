"""A plain script fails when it leaves out a test that it defines."""

import os
import subprocess
import sys
from pathlib import Path

import pytest
from dx_script_tests import unrun_tests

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

MAY_RUN = {
    "absltest main": "from absl.testing import absltest\n"
    + "class ATest(absltest.TestCase): pass\nabsltest.main()\n",
    "tensorflow main": "import tensorflow as tf\n"
    + "class ATest(tf.test.TestCase): pass\ntf.test.main()\n",
    "twisted main": "from twisted.trial import unittest\n"
    + "class ATest(unittest.TestCase): pass\nunittest.main()\n",
    "unittest program": CASE + "unittest.TestProgram()\n",
    "main from a star import": "from unittest import *\n"
    + "class ATest(TestCase): pass\nmain()\n",
    "third-party runner that loads by name": CASE
    + "import xmlrunner\nsuite = unittest.TestLoader().loadTestsFromName('__main__')\n"
    + "xmlrunner.XMLTestRunner().run(suite)\n",
    "imported decorator": "from registry import register\n@register\n" + FUNCTION,
    "imported decorator on a method": "from registry import register\n"
    + "class TestA:\n    @register\n    def test_a(self): pass\n",
    "imported metaclass": "import registry\n"
    + "class TestA(metaclass=registry.Meta):\n    def test_a(self): pass\n",
    "runner that gets the module name": "from registry import run_all\n"
    + FUNCTION
    + "run_all(__name__)\n",
    "module that imports itself": "import importlib\n"
    + FUNCTION
    + "importlib.import_module(__name__).test_a()\n",
    "subclasses of a base": "class Base: pass\n"
    + "class TestA(Base):\n    def test_a(self): pass\n"
    + "for case in Base.__subclasses__():\n    case().test_a()\n",
    "base that registers its subclasses": "cases = []\nclass Base:\n"
    + "    def __init_subclass__(cls): cases.append(cls)\n"
    + "class TestA(Base):\n    def test_a(self): pass\n"
    + "for case in cases:\n    case().test_a()\n",
}

LEFT_OUT = {
    "function": (FUNCTION, "test_a"),
    "async function": ("async " + FUNCTION, "test_a"),
    "function in an if": ("if True:\n    def test_a(): pass\n", "test_a"),
    "function that only calls itself": ("def test_a():\n    test_a()\n", "test_a"),
    "function that uses an import": (
        "import os\ndef test_a():\n    os.getcwd()\n",
        "test_a",
    ),
    "main block that runs nothing": (FUNCTION + MAIN + "print('done')\n", "test_a"),
    "one of two functions": (FUNCTION + "def test_b(): pass\ntest_a()\n", "test_b"),
    "case": (CASE, "ATest"),
    "case from a star import": (
        "from unittest import *\nclass ATest(TestCase): pass\n",
        "ATest",
    ),
    "case with a class method": (
        "import unittest\nclass ATest(unittest.TestCase):\n"
        + "    @classmethod\n    def setUpClass(cls): pass\n",
        "ATest",
    ),
    "pytest class": ("class TestA:\n    def test_a(self): pass\n", "TestA"),
}


def run_plain(script: Path) -> subprocess.CompletedProcess[str]:
    """Run script the way the plain runner does."""
    return subprocess.run(
        [sys.executable, "-B", "-I", "-Werror", "-Xdx_plain_runner", str(script)],
        cwd=script.parent,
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


@pytest.mark.parametrize("source", MAY_RUN.values(), ids=MAY_RUN.keys())
def test_script_that_may_run_its_tests_passes(source: str) -> None:
    """Whatever could find the tests by itself gets the benefit of the doubt."""
    assert unrun_tests(source.encode()) == []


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


def test_only_the_plain_runner_loads_the_parser(tmp_path: Path) -> None:
    """Other Python processes start without ast, unless coverage starts in them and loads it."""
    script = tmp_path / "script_test.py"
    script.write_text("import sys\nassert 'ast' not in sys.modules\n", encoding="utf-8")
    env = {
        name: value
        for name, value in os.environ.items()
        if not name.startswith("COVERAGE_")
    }
    result = subprocess.run([sys.executable, "-I", str(script)], check=False, env=env)
    assert result.returncode == 0
