"""Tests for the ansible-lint entry point."""

import ctypes
import importlib
import locale
import multiprocessing
import os
import pathlib
import py_compile
import shutil
import subprocess
import sys
import tempfile
import types
from collections.abc import Mapping, Sequence
from unittest import mock

import ansible_lint_main
import ansible_windows
import pytest

WCSWIDTH_WIDE_CELLS = 4


class TestAnsibleLintMain:
    """Windows guard and shim layout."""

    def test_windows_installs_posix_stand_ins(self) -> None:
        """Windows gets fcntl, termios, pwd, grp stand-ins and in-process CLIs."""
        seen: list[list[str]] = []

        class RecordingPopen:
            """Records the argument list of every started process."""

            def __init__(
                self, args: Sequence[str], *_rest: object, **_kwargs: object
            ) -> None:
                """Record args instead of starting a process."""
                seen.append(list(args))

        with (
            mock.patch.dict(sys.modules),
            mock.patch.dict(os.environ, {}, clear=True),
            mock.patch.dict(os.__dict__),
            mock.patch.dict(locale.__dict__),
            mock.patch.dict(tempfile.__dict__),
            mock.patch.object(sys, "meta_path", [*sys.meta_path]),
            mock.patch.dict(ctypes.cdll.__dict__),
            mock.patch.object(subprocess, "Popen", RecordingPopen),
            mock.patch.object(
                multiprocessing, "get_context", lambda method=None: method
            ),
        ):
            for name in ("fcntl", "termios", "pwd", "grp"):
                sys.modules.pop(name, None)
            os.__dict__.pop("getuid", None)
            os.__dict__.pop("register_at_fork", None)
            ansible_windows.install(
                "/x/ansible_lint_main.py", ansible_lint_main.SHIM_MODULES
            )
            fcntl = sys.modules["fcntl"]
            assert fcntl.flock(0, fcntl.LOCK_EX) is None
            assert fcntl.fcntl(0, fcntl.F_GETFD) == 0
            with pytest.raises(OSError, match="ioctl is not available"):
                fcntl.ioctl(1, 0)
            termios = sys.modules["termios"]
            with pytest.raises(termios.error):
                termios.tcgetattr(0)
            assert termios.TIOCGWINSZ == 0
            assert not hasattr(termios, "__all__")
            sys.modules.pop("tty", None)
            tty = importlib.import_module("tty")
            assert vars(tty)["error"] is termios.error
            with pytest.raises(KeyError):
                sys.modules["pwd"].getpwuid(0)
            with pytest.raises(KeyError):
                sys.modules["grp"].getgrgid(0)
            libc = ctypes.cdll.LoadLibrary(None)
            assert libc.wcswidth("ab界", 10) == WCSWIDTH_WIDE_CELLS
            assert libc.wcswidth("a\x1b", 10) == -1
            assert libc.wcwidth("́") == 0
            assert not hasattr(libc, "crypt_r")
            assert os.getuid() == ansible_windows.POSIX_ID
            assert multiprocessing.get_context("fork") == "spawn"
            assert os.environ["USERNAME"] == "dx"
            assert os.environ["PYTHONUTF8"] == "1"
            assert not hasattr(os, "register_at_fork")
            assert locale.getlocale() == ansible_windows.UTF8_LOCALE
            with tempfile.NamedTemporaryFile("w", encoding="utf-8") as file:
                file.write("play")
                file.close()
                assert pathlib.Path(file.name).read_text(encoding="utf-8") == "play"
            popen = subprocess.Popen
            popen(["ansible-playbook", "--syntax-check", "site.yml"])
            popen(["/usr/bin/git", "status"])
        assert seen == [
            [
                sys.executable,
                "/x/ansible_lint_main.py",
                "--ansible-shim",
                "ansible-playbook",
                "--syntax-check",
                "site.yml",
            ],
            ["/usr/bin/git", "status"],
        ]

    def test_windows_dataloader_escapes_the_path_separator(self) -> None:
        """The separator fix applies although the wheel ships unchecked bytecode."""
        module = "ansible.parsing.dataloader"
        with tempfile.TemporaryDirectory() as root:
            source = pathlib.Path(root, *module.split(".")).with_suffix(".py")
            source.parent.mkdir(parents=True)
            for directory in (source.parent.parent, source.parent):
                (directory / "__init__.py").touch()
            source.write_text(
                "import os\nimport re\n"
                "RE_TASKS = re.compile('(?:^|%s)+tasks%s?$' "
                "% (os.path.sep, os.path.sep))\n",
                encoding="utf-8",
            )
            py_compile.compile(
                str(source),
                doraise=True,
                invalidation_mode=py_compile.PycInvalidationMode.UNCHECKED_HASH,
            )
            with (
                mock.patch.dict(sys.modules),
                mock.patch.object(sys, "path", [root, *sys.path]),
                mock.patch.object(
                    sys,
                    "meta_path",
                    [ansible_windows.SourceFixFinder(), *sys.meta_path],
                ),
                mock.patch.object(os.path, "sep", "\\"),
            ):
                for name in list(sys.modules):
                    if name == "ansible" or name.startswith("ansible."):
                        sys.modules.pop(name, None)
                dataloader = importlib.import_module(module)
                assert dataloader.RE_TASKS.search("roles\\web\\tasks")

    def test_shims_on_path(self) -> None:
        """Every ansible shim is executable and PATH points at them."""
        with tempfile.TemporaryDirectory() as tmp:
            env = {"TMPDIR": tmp, "PATH": "/usr/bin"}
            shims = ansible_lint_main.prepare_env(env)
            assert env["PATH"] == shims
            for name in ansible_lint_main.SHIM_MODULES:
                program = shutil.which(name, path=env["PATH"])
                assert program is not None, name
                assert pathlib.Path(program).parent == pathlib.Path(shims), name
            assert env["ANSIBLE_LINT_SKIP_SCHEMA_UPDATE"] == "1"
            assert env["ANSIBLE_HOME"].startswith(tmp)

    def test_windows_shims_are_found_by_their_ending(self) -> None:
        """Windows gets a `.cmd` file for every ansible CLI."""
        with (
            tempfile.TemporaryDirectory() as tmp,
            mock.patch.object(ansible_lint_main, "IS_WINDOWS", new=True),
        ):
            shims = ansible_lint_main.prepare_env({"TMPDIR": tmp})
            found = {path.name for path in pathlib.Path(shims).iterdir()}
        assert found == {f"{name}.cmd" for name in ansible_lint_main.SHIM_MODULES}

    def test_paths_in_a_config_file_are_split_as_on_linux(self) -> None:
        """A path list may use `;`, or `:` next to drives and leading slashes."""
        split = ansible_windows.split_paths
        assert split("roles:shared") == ["roles", "shared"]
        assert split(r"C:\a;D:\b") == [r"C:\a", r"D:\b"]
        assert split("C:/a:D:/b") == ["C:/a", "D:/b"]
        assert split(r"C:\home\roles:/usr/share/roles") == [
            r"C:\home\roles",
            "/usr/share/roles",
        ]

    def run_main(
        self, argv: Sequence[str], inherited: Mapping[str, str]
    ) -> tuple[list[str], dict[str, str]]:
        """Run main with a stub tool and return (argv seen, env seen)."""
        argv_seen: list[str] = []
        env_seen: dict[str, str] = {}

        def entry() -> int:
            argv_seen.extend(sys.argv)
            env_seen.update(os.environ)
            return 0

        with tempfile.TemporaryDirectory() as tmp:
            env = dict(inherited, TMPDIR=tmp, PATH="/usr/bin")
            with (
                mock.patch.dict(os.environ, env, clear=True),
                mock.patch.object(
                    ansible_lint_main,
                    "import_module",
                    return_value=types.SimpleNamespace(_run_cli_entrypoint=entry),
                ),
                mock.patch.object(ansible_lint_main, "take_defaults_unparsed"),
                mock.patch.object(ansible_lint_main, "explain_a_broken_config"),
                mock.patch.object(ansible_lint_main, "name_modules_like_ansible"),
                mock.patch.object(ansible_lint_main, "report_rule_errors"),
                mock.patch.object(ansible_lint_main, "hide_ignored_findings"),
                mock.patch.object(ansible_lint_main, "fix_what_the_command_line_names"),
                mock.patch.object(ansible_lint_main, "answer_without_ansible_commands"),
            ):
                assert ansible_lint_main.main(argv) == 0
        return argv_seen, env_seen

    def test_collections_flag_is_removed_and_exported(self) -> None:
        """The leading flag becomes ANSIBLE_COLLECTIONS_PATH, not an lint arg."""
        argv, env = self.run_main(
            ["--dx-collections-path", "/a:/b", "--offline", "site.yml"],
            {"ANSIBLE_COLLECTIONS_PATH": "/host"},
        )
        assert argv[1:] == ["--offline", "site.yml"]
        assert env["ANSIBLE_COLLECTIONS_PATH"] == "/a:/b"

    def test_inherited_collections_path_is_cleared_without_the_flag(self) -> None:
        """A host ANSIBLE_COLLECTIONS_PATH never leaks into the run."""
        argv, env = self.run_main(
            ["--offline", "site.yml"],
            {"ANSIBLE_COLLECTIONS_PATH": "/host", "ANSIBLE_COLLECTIONS_PATHS": "/host"},
        )
        assert argv[1:] == ["--offline", "site.yml"]
        assert "ANSIBLE_COLLECTIONS_PATH" not in env
        assert "ANSIBLE_COLLECTIONS_PATHS" not in env

    def test_windows_installs_stand_ins_before_the_flag(self) -> None:
        """Windows installs the stand-ins, then still honours the collections flag."""
        with (
            mock.patch.object(ansible_lint_main, "IS_WINDOWS", new=True),
            mock.patch.object(ansible_windows, "install") as install,
        ):
            argv, env = self.run_main(
                ["--dx-collections-path", "/a", "site.yml"],
                {"USERPROFILE": "/users/someone"},
            )
        assert install.call_count == 1
        assert install.call_args.args[1] == ansible_lint_main.SHIM_MODULES
        assert argv[1:] == ["site.yml"]
        assert env["USERPROFILE"] == env["ANSIBLE_HOME"]
        assert env["USERPROFILE"].startswith(env["TMPDIR"])
        assert env["ANSIBLE_COLLECTIONS_PATH"] == "/a"
