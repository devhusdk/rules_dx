"""Checks the names stdlibgen writes for each mode."""

import os
import struct
import tempfile
import unittest
import zipfile
from pathlib import Path
from typing import override

import stdlibgen


def class_file(public: list[str], private: list[str]) -> bytes:
    """Return a minimal class file with the given methods."""
    names = public + private
    pool = b"".join(struct.pack(">BH", 1, len(name)) + name.encode() for name in names)
    methods = b"".join(
        struct.pack(">HHHH", 1 if name in public else 2, index, 0, 0)
        for index, name in enumerate(names, start=1)
    )
    header = struct.pack(">IHHH", 0xCAFEBABE, 0, 61, len(names) + 1)
    return (
        header
        + pool
        + struct.pack(">HHHHHH", 1, 0, 0, 0, 0, len(names))
        + methods
        + struct.pack(">H", 0)
    )


def assembly(variable: str) -> str:
    """Return the compiled library among the files the variable lists."""
    return next(f for f in os.environ[variable].split() if f.endswith(".dll"))


class StdlibgenTest(unittest.TestCase):
    """Runs stdlibgen on small inputs."""

    @override
    def setUp(self) -> None:
        """Create a scratch directory."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def jar(self, name: str, files: dict[str, bytes]) -> str:
        """Write a jar holding files and return its path."""
        path = self.root / name
        with zipfile.ZipFile(path, "w") as archive:
            for entry, data in files.items():
                archive.writestr(entry, data)
        return str(path)

    def source(self, name: str, text: str) -> str:
        """Write a text file and return its path."""
        path = self.root / name
        path.write_text(text, encoding="utf-8", newline="")
        return str(path)

    def test_writes_sorted_names(self) -> None:
        """Each mode writes its names sorted, one per line."""
        classes = self.jar(
            "lib.jar",
            dict.fromkeys(
                [
                    "b/Thing.class",
                    "a/pkg$inner$.class",
                    "META-INF/v/skip.class",
                    "TopLevel.class",
                    "b/readme.txt",
                ],
                b"",
            ),
        )
        sources = self.jar(
            "lib-sources.jar", {"X.kt": b'@file:JvmName("X")\npackage c.d\n'}
        )
        scala = self.jar(
            "scala.jar",
            {
                "scala/Option.class": b"",
                "scala/math/package$.class": class_file(
                    ["abs", "<init>", "a$b"], ["hidden"]
                ),
                "scala/Predef$.class": class_file(["println", "Map"], []),
                "scala/Option$Inner.class": b"",
            },
        )
        option = self.source(
            "option.mli",
            """(** module Comment : sig end *)
            val quote : char = '"'
            val text : string = "module Quoted : sig end"
            module B : sig module Deep : sig end end
            module A (X : S) : T with module M = X
            module type S = sig end
            module rec C : S and D : S
            val pack : (module S) -> unit
            """,
        )
        julia = [
            self.source("Manifest.toml", '[[deps.Dates]]\nuuid = "d"\n'),
            self.source(
                "Registry.toml",
                '[packages]\ns = { name = "Suite" }\no = { name = "Other" }\n',
            ),
            self.source("Suite.version", ""),
        ]
        beams = [
            "x/ebin/Elixir.Kernel.beam",
            "y/ebin/Elixir.Access.beam",
            "z/ebin/Elixir.Kernel.beam",
        ]
        applications = ["lib/stdlib-7.1/ebin/lists.beam", "lib/ssl-11.4/ebin/ssl.beam"]
        ruby = ["r/stdlib/set.rb", "r/stdlib/x86_64-linux/etc.so"]
        builtins = (
            "complex\nenumerator\netc\nfiber\nrational\nruby2_keywords\nset\nthread\n"
        )
        configs = [
            self.source(f"{name}.conf", text)
            for name, text in [
                (
                    "owner",
                    "name: owner\nexposed-modules:\n    Data.Own Data.Shared\nhidden-modules: H\n",
                ),
                (
                    "again",
                    "name: again\nexposed-modules:\n    Data.Again, Data.Own from o:Data.Own\n",
                ),
                (
                    "base",
                    "name: base\nexposed-modules:\n    Prelude, Data.Shared from o:Data.Shared\n",
                ),
                ("rts", "name: rts\n"),
            ]
        ]
        modules = "Data.Again again\nData.Own owner\nData.Shared base\nPrelude base\n"
        for mode, inputs, want in [
            ("haskell", configs, modules),
            ("ruby", ruby, builtins),
            ("otp", applications, "lists stdlib\nssl ssl\n"),
            ("packages", [classes, sources], "a\na.pkg\na.pkg.inner\nb\nc.d\n"),
            ("members", [scala], "scala.Map\nscala.Option\nscala.math.abs\n"),
            ("beams", beams, "Access\nKernel\n"),
            ("interfaces", [option], "Option A B C D\n"),
            ("julia", julia, "Dates d\nSuite s\n"),
        ]:
            with self.subTest(mode=mode):
                out = self.root / "out.txt"
                stdlibgen.main([mode, str(out), *inputs])
                assert out.read_text(encoding="utf-8") == want

    def test_reads_inputs_listed_in_a_file(self) -> None:
        """An @file stands for the inputs on its lines."""
        listed = self.source("inputs", "x/Elixir.Kernel.beam\r\ny/Elixir.Access.beam")
        out = self.root / "out.txt"
        stdlibgen.main(["beams", str(out), f"@{listed}"])
        assert out.read_text(encoding="utf-8") == "Access\nKernel\n"

    def test_reads_public_namespaces_of_assemblies(self) -> None:
        """Only namespaces with a public type count, with the ones that hold them."""
        names = stdlibgen.collect("namespaces", [assembly("SHAPES")])
        assert names == {"Shapes", "Shapes.Round"}

    def test_reads_fsharp_modules(self) -> None:
        """Public modules count, nested and suffixed ones by their source names."""
        names = stdlibgen.collect("fsharp", [assembly("TOOLS")])
        sample = "Microsoft.FSharp.Sample"
        public = {f"{sample}{m}" for m in ("", ".BoxModule", ".Outer", ".Outer.Inner")}
        public |= {"Microsoft", "Microsoft.FSharp"}
        short = {n.removeprefix("Microsoft.") for n in public if "FSharp" in n}
        assert names == public | short


if __name__ == "__main__":
    unittest.main()
