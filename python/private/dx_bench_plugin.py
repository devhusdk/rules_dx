"""pytest plugin that turns the pytest-benchmark JSON into dx-bench.json."""

import json
import os
import pathlib
import warnings
from collections.abc import Callable, Generator
from importlib import import_module
from typing import Any, Protocol


class _Config(Protocol):
    """The slice of pytest.Config the plugin reads."""

    option: Any


class _Session(Protocol):
    """The slice of pytest.Session the plugin reads."""

    testsfailed: int


_Finish = Callable[[_Session], Generator[None, None, None]]

# Why: the project brings its own pytest, so this library cannot depend on one.
_hookimpl: Callable[..., Callable[[_Finish], _Finish]] = import_module(
    "pytest"
).hookimpl


def convert(benchmark_json: dict[str, Any]) -> dict[str, Any]:
    """Return the dx-bench/v1 document for one pytest-benchmark document.

    Parameters
    ----------
    benchmark_json : dict[str, Any]
        The parsed pytest-benchmark JSON document.

    Returns
    -------
    dict[str, Any]
        The dx-bench/v1 document.

    """
    results = [
        {
            "name": entry["fullname"],
            "unit": "s",
            "mean": entry["stats"]["mean"],
            "stddev": entry["stats"]["stddev"],
            "iterations": entry["stats"]["rounds"],
        }
        for entry in benchmark_json["benchmarks"]
    ]
    return {"schema": "dx-bench/v1", "results": results}


def pytest_cmdline_main(config: _Config) -> None:
    """Measure under dx bench, and run each benchmark once elsewhere.

    dx bench sets DX_BENCH=1. The numbers then go to benchmark.json in the undeclared
    outputs. Runs before the session configures plugins, so pytest-benchmark sees the
    options.

    Parameters
    ----------
    config : _Config
        The pytest configuration object.

    """
    if os.environ.get("DX_BENCH") != "1":
        # Why: pytest-benchmark rejects --benchmark-only together with --benchmark-disable.
        config.option.benchmark_only = False
        config.option.benchmark_disable = True
        return
    out_dir = os.environ.get("TEST_UNDECLARED_OUTPUTS_DIR", "")
    if out_dir and getattr(config.option, "benchmark_json", None) is None:
        config.option.benchmark_json = str(pathlib.Path(out_dir) / "benchmark.json")


@_hookimpl(hookwrapper=True, tryfirst=True)
def pytest_sessionfinish(session: _Session) -> Generator[None, None, None]:
    """Let pytest report the failures of a run that measured nothing.

    pytest-benchmark warns when it has no numbers to save. Under -Werror that warning
    ends pytest before it prints why the benchmarks failed.

    Parameters
    ----------
    session : _Session
        The pytest session object.

    Returns
    -------
    Generator[None, None, None]
        The hook wrapper around the plugins that save the numbers and print the summary.

    """
    with warnings.catch_warnings():
        if session.testsfailed:
            warnings.filterwarnings("ignore", message="Not saving anything")
        yield


def pytest_unconfigure(config: _Config) -> None:
    """Write dx-bench.json once pytest-benchmark has written its JSON file.

    Parameters
    ----------
    config : _Config
        The pytest configuration object.

    """
    source = getattr(config.option, "benchmark_json", None)
    out_dir = os.environ.get("TEST_UNDECLARED_OUTPUTS_DIR", "")
    if source is None or not out_dir:
        return
    path = pathlib.Path(source)
    if not path.is_file() or not path.stat().st_size:
        return
    document = convert(json.loads(path.read_text(encoding="utf-8")))
    pathlib.Path(out_dir, "dx-bench.json").write_text(
        json.dumps(document), encoding="utf-8"
    )
