"""Covers the fail-closed, import-free behavior of the griffe driver."""

import contextlib
import io
import json
import pathlib
import sys
from collections.abc import Sequence
from unittest import mock

from tool_bootstrap import Dynamic

sys.path.insert(0, str(pathlib.Path(__file__).absolute().parents[1]))

import griffe_dump
import pytest
from link_directory import link_directory


class TestGriffeDump:
    """Runs the driver over small trees in a private directory."""

    @pytest.fixture(autouse=True)
    def _private_root(self, tmp_path: pathlib.Path) -> None:
        """Take a private root."""
        self.base = tmp_path
        self.root = self.base / "root"
        self.root.mkdir()
        self.out = self.base / "out.json"

    def write(self, relative: str, text: str = "") -> None:
        """Write one file under the root."""
        path = self.root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def run_driver(self, package: str, docstyle: str = "google") -> int:
        """Return the exit code of one run, stderr silenced."""
        argv = [
            "--root",
            str(self.root),
            "--package",
            package,
            "--docstyle",
            docstyle,
            "--out",
            str(self.out),
        ]
        captured = io.StringIO()
        with contextlib.redirect_stderr(captured):
            code = griffe_dump.main(argv)
        self.stderr = captured.getvalue()
        return code

    def test_a_missing_distribution_version_is_written_as_unknown(self) -> None:
        """Runfiles without package metadata still write a string version."""
        self.write("pkg/__init__.py", '"""Doc."""\n')
        real = griffe_dump.import_module

        def fake(module: str) -> Dynamic:
            if module == "importlib.metadata":
                return mock.Mock(version=mock.Mock(return_value=None))
            return real(module)

        with mock.patch.object(griffe_dump, "import_module", fake):
            assert self.run_driver("pkg") == 0, self.stderr
        document = json.loads(self.out.read_text(encoding="utf-8"))
        assert document["griffe"] == "unknown"

    def test_dumps_a_package(self) -> None:
        """A plain package writes the header and the module."""
        self.write(
            "pkg/__init__.py", '"""Doc."""\n\ndef f(a: int) -> int:\n    """F."""\n'
        )
        assert self.run_driver("pkg") == 0, self.stderr
        document = json.loads(self.out.read_text(encoding="utf-8"))
        assert document["format"] == 1
        assert document["package"] == "pkg"
        assert document["docstyle"] == "google"
        assert document["module"]["members"]["f"]["returns"] == "int"

    @pytest.mark.parametrize(
        ("header", "encoding"),
        [("", "utf-8-sig"), ("# -*- coding: latin-1 -*-\n", "latin-1")],
    )
    def test_a_source_is_decoded_as_python_decodes_it(
        self, header: str, encoding: str
    ) -> None:
        """A byte order mark or a declared encoding is not a broken source."""
        self.write("pkg/__init__.py", '"""Doc."""\n')
        text = f'{header}"""\u00e9t\u00e9."""\n'
        (self.root / "pkg" / "sub.py").write_bytes(text.encode(encoding))
        assert self.run_driver("pkg") == 0, self.stderr
        document = json.loads(self.out.read_text(encoding="utf-8"))
        sub = document["module"]["members"]["sub"]
        assert sub["docstring"]["value"] == "\u00e9t\u00e9."

    def test_paths_are_relative_to_the_root(self) -> None:
        """No path in the dump names the root or the directory the build ran in."""
        self.write("pkg/__init__.py", '"""Doc."""\n')
        self.write("pkg/sub.py", '"""Sub."""\n')
        self.root = pathlib.Path("root")
        with contextlib.chdir(self.base):
            assert self.run_driver("pkg") == 0, self.stderr
        text = self.out.read_text(encoding="utf-8")
        assert str(self.base) not in text
        document = json.loads(text)
        assert document["module"]["filepath"] == "pkg/__init__.py"
        assert document["module"]["relative_filepath"] == "pkg/__init__.py"
        assert document["module"]["members"]["sub"]["filepath"] == "pkg/sub.py"

    def test_a_package_folder_in_the_working_directory_is_not_loaded(self) -> None:
        """A flat layout has the sources next to the staged copy."""
        self.write("pkg/__init__.py", '"""Staged."""\n')
        source = self.base / "work" / "pkg"
        source.mkdir(parents=True)
        (source / "__init__.py").write_text('"""Source."""\n', encoding="utf-8")
        with contextlib.chdir(source.parent):
            assert self.run_driver("pkg") == 0, self.stderr
        document = json.loads(self.out.read_text(encoding="utf-8"))
        assert document["module"]["docstring"]["value"] == "Staged."

    def test_symlink_staged_package_is_accepted(self) -> None:
        """A package linked to a directory outside the root still resolves."""
        source = self.base / "source"
        (source / "pkg").mkdir(parents=True)
        (source / "pkg" / "__init__.py").write_text('"""Doc."""\n', encoding="utf-8")
        link_directory(self.root / "pkg", source / "pkg")
        assert self.run_driver("pkg") == 0, self.stderr

    def test_missing_package_fails(self) -> None:
        """An absent package exits 1 without output."""
        assert self.run_driver("absent") == 1
        assert not self.out.exists()

    def test_syntax_error_in_a_submodule_fails(self) -> None:
        """A broken submodule exits 1 without output."""
        self.write("pkg/__init__.py", '"""Doc."""\n')
        self.write("pkg/broken.py", "def f(:\n")
        assert self.run_driver("pkg") == 1
        assert not self.out.exists()

    def test_compiled_module_fails(self) -> None:
        """A compiled module cannot be read statically."""
        self.write("pkg/__init__.py", '"""Doc."""\n')
        self.write("pkg/_core.cpython-312-x86_64-linux-gnu.so")
        assert self.run_driver("pkg") == 1
        assert not self.out.exists()

    def test_nothing_is_imported(self) -> None:
        """Import-time side effects never run."""
        sentinel = self.base / "sentinel"
        code = (
            f"open({str(sentinel)!r}, 'w').close()\n"
            "try:\n    import dx_missing_module\nexcept ImportError:\n    pass\n"
        )
        self.write("pkg/__init__.py", '"""Doc."""\n' + code)
        self.write("pkg/sub.py", code)
        assert self.run_driver("pkg") == 0, self.stderr
        assert not sentinel.exists()
        assert "pkg" not in sys.modules


class TestStage:
    """Copies candidate sources into the griffe root."""

    @pytest.fixture(autouse=True)
    def _private_execroot(self, tmp_path: pathlib.Path) -> None:
        """Take a private execroot."""
        self.base = tmp_path
        self.root = str(self.base / "out" / "x.pyroot")

    def source(self, path: str, text: str = "x = 1\n") -> str:
        """Write one execroot file and return its path."""
        full = self.base / path
        full.parent.mkdir(parents=True, exist_ok=True)
        full.write_text(text, encoding="utf-8")
        return str(full)

    def stage(
        self, rows: Sequence[Sequence[str]], imports: Sequence[str] = ()
    ) -> list[str]:
        """Stage rows for package pkg of library //lib:pkg."""
        target = griffe_dump.StageTarget(
            "ws", "pkg", self.root, "//lib:docs", "//lib:pkg"
        )
        return griffe_dump.stage(rows, list(imports), target)

    def test_longest_import_root_wins(self) -> None:
        """The file is rebased on the longest matching import root."""
        path = self.source("src/py/pkg/a.py")
        lines = self.stage([(path, "src/py/pkg/a.py", "0")], ["ws/src", "ws/src/py"])
        assert lines == ["pkg/a.py\tsrc/py/pkg/a.py\t0\n"]
        assert (
            pathlib.Path(self.root, "pkg/a.py").read_text(encoding="utf-8") == "x = 1\n"
        )

    def test_non_python_and_out_of_package_files_are_skipped(self) -> None:
        """Only .py and .pyi files under the package are staged."""
        rows = [
            (self.source("pkg/data.txt"), "pkg/data.txt", "0"),
            (self.source("other/b.py"), "other/b.py", "0"),
            (self.source("pkg.pyi"), "pkg.pyi", "0"),
        ]
        lines = self.stage(rows)
        assert lines == ["pkg.pyi\tpkg.pyi\t0\n"]
        assert not pathlib.Path(self.root, "pkg/data.txt").exists()
        assert not pathlib.Path(self.root, "other").exists()

    def test_external_repository_file_is_repo_relative(self) -> None:
        """A file of another repository drops its ../repo prefix."""
        path = self.source("external/dep/pkg/__init__.py")
        lines = self.stage([(path, "../dep/pkg/__init__.py", "0")])
        assert lines == ["pkg/__init__.py\tpkg/__init__.py\t0\n"]

    def test_two_files_staging_as_one_path_fail(self) -> None:
        """The first file seen is named as the original."""
        first = self.source("a/pkg/m.py")
        second = self.source("b/pkg/m.py")
        rows = [(first, "a/pkg/m.py", "0"), (second, "b/pkg/m.py", "0")]
        with pytest.raises(griffe_dump.StageError) as raised:
            self.stage(rows, ["ws/a", "ws/b"])
        assert (
            str(raised.value) == f"docs of //lib:docs: {first} and {second} "
            "both stage as pkg/m.py"
        )

    def test_no_source_fails(self) -> None:
        """A library without a file of the package fails."""
        with pytest.raises(griffe_dump.StageError) as raised:
            self.stage([(self.source("other/b.py"), "other/b.py", "0")])
        assert (
            str(raised.value) == "docs of //lib:docs: library //lib:pkg "
            "has no Python source for package 'pkg'"
        )

    def test_generated_flag_is_kept_and_lines_sorted(self) -> None:
        """The generated flag of each row reaches the manifest."""
        rows = [
            (self.source("bazel-out/bin/pkg/z.py"), "pkg/z.py", "1"),
            (self.source("pkg/a.py"), "pkg/a.py", "0"),
        ]
        assert self.stage(rows) == [
            "pkg/a.py\tpkg/a.py\t0\n",
            "pkg/z.py\tpkg/z.py\t1\n",
        ]

    def run_main(self, text: str) -> int:
        """Stage and dump package pkg with the given text over a stale root."""
        path = self.source("pkg/__init__.py", text)
        self.source("out/x.pyroot/pkg/stale.py", "def f(:\n")
        sources = self.base / "sources.txt"
        sources.write_text(f"{path}\tpkg/__init__.py\t0\n", encoding="utf-8")
        imports = self.base / "imports.txt"
        imports.write_text("", encoding="utf-8")
        argv = ["--root", self.root, "--package", "pkg", "--docstyle", "google"]
        argv += ["--out", str(self.base / "out.json")]
        argv += ["--sources", str(sources), "--imports", str(imports)]
        argv += ["--workspace", "ws", "--label", "//lib:docs", "--library", "//lib:pkg"]
        argv += ["--manifest", str(self.base / "srcs.tsv")]
        return griffe_dump.main(argv)

    def test_main_writes_the_manifest_and_dumps(self) -> None:
        """The staging flags write the manifest and the dump, and remove the root."""
        assert self.run_main('"""Doc."""\n') == 0
        assert (self.base / "srcs.tsv").read_text(
            encoding="utf-8"
        ) == "pkg/__init__.py\tpkg/__init__.py\t0\n"
        document = json.loads((self.base / "out.json").read_text(encoding="utf-8"))
        assert document["module"]["docstring"]["value"] == "Doc."
        assert not pathlib.Path(self.root).exists()

    def test_main_removes_the_root_when_the_dump_fails(self) -> None:
        """A failed dump leaves no staged source behind."""
        assert self.run_main("def f(:\n") == 1
        assert not (self.base / "out.json").exists()
        assert not pathlib.Path(self.root).exists()
