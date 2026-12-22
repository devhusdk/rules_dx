"""ansible-lint entry point with ansible-* shims on PATH."""

import importlib
import logging
import os
import pathlib
import shlex
import sys
import tempfile
from collections.abc import MutableMapping, Sequence

sys.path.insert(0, str(pathlib.Path(__file__).absolute().parent))

import ansible_windows
from tool_bootstrap import Dynamic, import_tool, site_packages

COLLECTIONS_FLAG = "--dx-collections-path"
COLLECTIONS_ARGS = 2
USAGE_ERROR = 2
SHIM_MODULES = {
    "ansible": "ansible.cli.adhoc",
    "ansible-config": "ansible.cli.config",
    "ansible-doc": "ansible.cli.doc",
    "ansible-galaxy": "ansible.cli.galaxy",
    "ansible-playbook": "ansible.cli.playbook",
}
SHIM_MODE = 0o755
IS_WINDOWS = os.name == "nt"
SCRIPT = str(pathlib.Path(__file__).absolute())


def shim_main(name: str, args: Sequence[str]) -> int:
    """Run one ansible CLI in-process under its shim name.

    Parameters
    ----------
    name : str
        Shim name, a key of SHIM_MODULES.
    args : Sequence[str]
        Arguments passed to the CLI.

    Returns
    -------
    int
        The CLI's exit code.

    """
    for site in reversed(site_packages()):
        sys.path.insert(0, str(site))
    module = importlib.import_module(SHIM_MODULES[name])
    sys.argv = [name, *list(args)]
    return int(module.main())


def write_shims(directory: str, script: str) -> str:
    """Write one executable shell shim per ansible CLI and return the directory.

    Parameters
    ----------
    directory : str
        Directory that receives the shims.
    script : str
        Entry point each shim re-invokes.

    Returns
    -------
    str
        The shim directory.

    """
    root = pathlib.Path(directory)
    root.mkdir(parents=True, exist_ok=True)
    for name in SHIM_MODULES:
        path = root / name
        body = (
            f"#!/bin/sh\nexec {shlex.quote(sys.executable)} {shlex.quote(script)} "
            f'--ansible-shim {shlex.quote(name)} "$@"\n'
        )
        path.write_text(body, encoding="utf-8")
        path.chmod(SHIM_MODE)
    return directory


def prepare_env(environ: MutableMapping[str, str], collections: str = "") -> str:
    """Export import roots, shim PATH, cache dirs and the collections path into environ.

    Parameters
    ----------
    environ : MutableMapping[str, str]
        Environment to update.
    collections : str
        Value for ANSIBLE_COLLECTIONS_PATH; empty leaves it unset.

    Returns
    -------
    str
        The shim directory now on PATH.

    """
    tmp = pathlib.Path(
        environ.get("TMPDIR") or environ.get("TEMP") or tempfile.gettempdir()
    )
    sites = [str(site) for site in site_packages()]
    existing = environ.get("PYTHONPATH", "")
    if existing:
        sites.append(existing)
    if sites:
        environ["PYTHONPATH"] = os.pathsep.join(sites)
    shims = write_shims(str(tmp / "ansible-bin"), SCRIPT)
    environ["PATH"] = shims
    environ.setdefault("ANSIBLE_HOME", str(tmp / "ansible-home"))
    environ.setdefault("ANSIBLE_LOCAL_TEMP", str(tmp / "ansible-local"))
    environ.setdefault("XDG_CACHE_HOME", str(tmp / "ansible-cache"))
    environ["ANSIBLE_COLLECTIONS_SCAN_SYS_PATH"] = "False"
    environ.pop("ANSIBLE_COLLECTIONS_PATH", None)
    environ.pop("ANSIBLE_COLLECTIONS_PATHS", None)
    if collections:
        environ["ANSIBLE_COLLECTIONS_PATH"] = collections
    environ["ANSIBLE_LINT_SKIP_SCHEMA_UPDATE"] = "1"
    return shims


class RuleErrors(logging.Handler):
    """Collects the rule exceptions ansible-lint logs and then ignores.

    ansible-lint passes the exception object as an argument of the log record,
    so no message text is matched.
    """

    def __init__(self) -> None:
        """Start with no collected errors."""
        super().__init__()
        self.messages: list[str] = []

    def emit(self, record: logging.LogRecord) -> None:
        """Keep the message of a record that carries an exception.

        Parameters
        ----------
        record : logging.LogRecord
            Record logged by the rule base class.

        """
        if any(isinstance(arg, Exception) for arg in record.args or ()):
            self.messages.append(record.getMessage())

    def take(self) -> list[str]:
        """Return the collected messages and forget them.

        Returns
        -------
        list[str]
            One message per rule that raised since the last call.

        """
        taken, self.messages = self.messages, []
        return taken


def report_rule_errors() -> None:
    """Report a rule that raised as ansible-lint's own internal-error finding.

    ansible-lint counts such a rule as passed. The findings are added after its
    tag filter, so a config that selects some tags cannot hide them.
    """
    errors = RuleErrors()
    logger = import_tool("ansiblelint._internal.rules", "_logger")
    logger.setLevel(logging.WARNING)
    logger.addHandler(errors)
    match_error = import_tool("ansiblelint.errors", "MatchError")
    collection = import_tool("ansiblelint.rules", "RulesCollection")
    run = collection.run

    def run_rules(
        rules: Dynamic, file: Dynamic, *args: Dynamic, **kwargs: Dynamic
    ) -> list[Dynamic]:
        found = list(run(rules, file, *args, **kwargs))
        found.extend(
            match_error(message=message, lintable=file, rule=rules["internal-error"])
            for message in errors.take()
        )
        return found

    collection.run = run_rules


def main(argv: Sequence[str] | None = None) -> int:
    """Run ansible-lint, or one ansible shim when invoked as a dispatcher.

    Parameters
    ----------
    argv : Sequence[str] | None
        Command line without the program name; defaults to sys.argv.

    Returns
    -------
    int
        The exit code.

    """
    args = list(sys.argv[1:] if argv is None else argv)
    if IS_WINDOWS:
        ansible_windows.install(SCRIPT, SHIM_MODULES)
    if args[:1] == ["--ansible-shim"]:
        return shim_main(args[1], args[2:])
    collections = ""
    if args[:1] == [COLLECTIONS_FLAG]:
        if len(args) < COLLECTIONS_ARGS:
            sys.stderr.write(f"ansible_lint: {COLLECTIONS_FLAG} needs a value\n")
            return USAGE_ERROR
        collections = args[1]
        args = args[2:]
    prepare_env(os.environ, collections)
    sys.argv = ["ansible-lint", *args]
    entry = import_tool("ansiblelint.__main__", "_run_cli_entrypoint")
    report_rule_errors()
    return int(entry())


if __name__ == "__main__":
    sys.exit(main())
