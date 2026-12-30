"""python_bench measures under dx bench and runs each benchmark once elsewhere."""

import json
import os
import subprocess
import sys
from pathlib import Path

import dx_bench_plugin
import pytest
from pytest_benchmark import plugin

PLUGINS = [
    argument
    for module in (plugin, dx_bench_plugin)
    for argument in ("-p", module.__name__)
]
ROUNDS = 3

BENCH = """
from pathlib import Path

def call(name):
    with Path(__file__).with_name(name).open("a") as calls:
        calls.write("x")

def test_auto(benchmark):
    benchmark(call, "auto")

def test_pedantic(benchmark):
    benchmark.pedantic(call, args=("pedantic",), rounds=3)

def test_plain():
    call("plain")
"""

BROKEN = """
def fail():
    raise ValueError("broken benchmark")

def test_broken(benchmark):
    benchmark(fail)
"""

UNLOADABLE = """
raise ValueError("broken benchmark")
"""

UNUSED = """
def test_plain():
    pass
"""


def run_bench(
    tmp_path: Path, source: str, *args: str, dx_bench: str | None = None
) -> subprocess.CompletedProcess[str]:
    """Run source with the arguments that python_bench passes."""
    script = tmp_path / "sample_bench.py"
    script.write_text(source, encoding="utf-8")
    unset = {"DX_BENCH", "PYTHONDONTWRITEBYTECODE"}
    env = {name: value for name, value in os.environ.items() if name not in unset}
    env["PYTEST_DISABLE_PLUGIN_AUTOLOAD"] = "1"
    env["PYTHONPYCACHEPREFIX"] = str(tmp_path.parent / "pycache")
    env["TEST_UNDECLARED_OUTPUTS_DIR"] = str(tmp_path)
    if dx_bench is not None:
        env["DX_BENCH"] = dx_bench
    command = [sys.executable, "-Werror", "-m", "pytest", *PLUGINS]
    return subprocess.run(
        [*command, "--benchmark-only", "-p", "no:cacheprovider", *args, str(script)],
        cwd=tmp_path,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )


def calls(tmp_path: Path, name: str) -> int:
    """Return how often the sample called name."""
    path = tmp_path / name
    return len(path.read_text(encoding="utf-8")) if path.exists() else 0


@pytest.mark.parametrize("dx_bench", [None, "0"])
def test_each_benchmark_runs_once(tmp_path: Path, dx_bench: str | None) -> None:
    """Without DX_BENCH=1 nothing is measured and no numbers are written."""
    result = run_bench(tmp_path, BENCH, dx_bench=dx_bench)
    assert result.returncode == 0, result.stdout + result.stderr
    assert [calls(tmp_path, name) for name in ("auto", "pedantic", "plain")] == [
        1,
        1,
        1,
    ]
    assert not (tmp_path / "dx-bench.json").exists()


def test_dx_bench_measures(tmp_path: Path) -> None:
    """DX_BENCH=1 runs every round and writes one row per benchmark."""
    result = run_bench(
        tmp_path,
        BENCH,
        "--benchmark-max-time=0",
        f"--benchmark-min-rounds={ROUNDS}",
        dx_bench="1",
    )
    assert result.returncode == 0, result.stdout + result.stderr
    assert calls(tmp_path, "auto") > ROUNDS
    assert calls(tmp_path, "pedantic") == ROUNDS
    assert calls(tmp_path, "plain") == 0
    document = json.loads((tmp_path / "dx-bench.json").read_text(encoding="utf-8"))
    assert {
        row["name"].rpartition("::")[2]: row["iterations"]
        for row in document["results"]
    } == {
        "test_auto": ROUNDS,
        "test_pedantic": ROUNDS,
    }


@pytest.mark.parametrize("dx_bench", [None, "1"])
@pytest.mark.parametrize(
    ("source", "code", "results"),
    [
        (BROKEN, 1, None),
        (BROKEN + BENCH, 1, ["test_auto", "test_pedantic"]),
        (UNLOADABLE, 2, None),
    ],
    ids=["alone", "beside_others", "at_import"],
)
def test_broken_benchmark_shows_its_error(
    tmp_path: Path,
    source: str,
    code: int,
    results: list[str] | None,
    dx_bench: str | None,
) -> None:
    """A benchmark that raises fails the test with its own error, measured or not."""
    result = run_bench(tmp_path, source, "--benchmark-max-time=0", dx_bench=dx_bench)
    assert result.returncode == code, result.stdout + result.stderr
    assert "ValueError: broken benchmark" in result.stdout
    assert "PytestBenchmarkWarning" not in result.stdout + result.stderr
    written = tmp_path / "dx-bench.json"
    assert written.exists() == (dx_bench == "1" and results is not None)
    if written.exists():
        rows = json.loads(written.read_text(encoding="utf-8"))["results"]
        assert [row["name"].rpartition("::")[2] for row in rows] == results


def test_no_benchmark_is_an_error(tmp_path: Path) -> None:
    """Under dx bench a file whose tests measure nothing fails and says so."""
    result = run_bench(tmp_path, UNUSED, dx_bench="1")
    assert result.returncode != 0
    assert "no benchmarks have been run" in result.stderr
