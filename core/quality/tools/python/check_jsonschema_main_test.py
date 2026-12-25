"""Tests for the check_jsonschema entry point."""

import importlib
import json
import pathlib
import subprocess
import sys
import tempfile
import unittest
from collections.abc import Callable, Mapping
from unittest import mock

import check_jsonschema_main

ACCEPTED = {
    "http://json-schema.org/draft-04/schema",
    "http://json-schema.org/draft-06/schema",
    "http://json-schema.org/draft-07/schema",
    "https://json-schema.org/draft/2019-09/schema",
    "https://json-schema.org/draft/2020-12/schema",
}
DRAFT_03 = "http://json-schema.org/draft-03/schema"

DRIVER = """
import runpy, socket, sys
def refuse(*args, **kwargs):
    raise OSError("network blocked")
socket.socket.connect = refuse
socket.create_connection = refuse
sys.argv = sys.argv[1:]
runpy.run_path(sys.argv[0], run_name="__main__")
"""


class CheckJsonschemaMainTest(unittest.TestCase):
    """Checks the offline reference map."""

    def run_tool(
        self,
        schema: Mapping[str, object],
        instance: Mapping[str, object],
        mapping: Callable[[pathlib.Path], dict[str, str]],
    ) -> subprocess.CompletedProcess[str]:
        """Run the wrapper with sockets blocked and return the process."""
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            paths: dict[str, pathlib.Path] = {}
            for name, body in (("schema.json", schema), ("data.json", instance)):
                paths[name] = root / name
                paths[name].write_text(json.dumps(body), encoding="utf-8")
            refs = root / "refs.json"
            refs.write_text(json.dumps(mapping(root)), encoding="utf-8")
            main = (
                pathlib.Path(check_jsonschema_main.__file__).absolute().parent
                / "check_jsonschema_main.py"
            )
            return subprocess.run(
                [
                    sys.executable,
                    "-c",
                    DRIVER,
                    str(main),
                    "--dx-ref-map",
                    str(refs),
                    "--schemafile",
                    str(paths["schema.json"]),
                    "--no-cache",
                    str(paths["data.json"]),
                ],
                capture_output=True,
                text=True,
                check=False,
            )

    def test_patch_target_exists(self) -> None:
        """The private hook the wrapper replaces is still there."""
        resolver = importlib.import_module("check_jsonschema.schema_loader.resolver")
        assert callable(resolver.create_retrieve_callable)

    def test_pop_ref_map_removes_the_flag(self) -> None:
        """Both spellings leave the tool's own argv clean."""
        argv = ["x", "--dx-ref-map", "m.json", "--a"]
        assert check_jsonschema_main.pop_ref_map(argv) == "m.json"
        assert argv == ["x", "--a"]
        argv = ["x", "--dx-ref-map=n.json"]
        assert check_jsonschema_main.pop_ref_map(argv) == "n.json"
        assert argv == ["x"]

    def test_mapped_ref_resolves_without_network(self) -> None:
        """A pinned https ref is served from disk."""
        schema = {
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$id": "https://example.test/root.json",
            "properties": {"name": {"$ref": "defs.json"}},
        }

        def mapping(tmp: pathlib.Path) -> dict[str, str]:
            defs = tmp / "defs.json"
            defs.write_text(json.dumps({"type": "string"}), encoding="utf-8")
            return {"https://example.test/defs.json": str(defs)}

        good = self.run_tool(schema, {"name": "a"}, mapping)
        assert good.returncode == 0, good.stderr
        bad = self.run_tool(schema, {"name": 1}, mapping)
        assert bad.returncode == 1, bad.stderr

    def test_unmapped_https_ref_fails(self) -> None:
        """An https ref outside the map fails instead of downloading."""
        schema = {
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$id": "https://example.test/root.json",
            "properties": {"name": {"$ref": "other.json"}},
        }
        result = self.run_tool(schema, {"name": "a"}, lambda _tmp: {})
        assert result.returncode != 0, result.stdout

    def test_unmapped_https_ref_is_refused_before_any_fallback(self) -> None:
        """Only an unmapped relative ref reaches the tool's own retrieval."""
        unretrievable = importlib.import_module("referencing.exceptions").Unretrievable
        fallback_uris: list[str] = []

        def original(*_args: object) -> Callable[[str], object]:
            return fallback_uris.append

        resolver = importlib.import_module("check_jsonschema.schema_loader.resolver")
        adapter = importlib.import_module("requests.adapters").HTTPAdapter
        parsers = importlib.import_module("check_jsonschema.parsers").ParserSet()
        refused: list[str] = []
        with (
            mock.patch.object(resolver, "create_retrieve_callable", original),
            mock.patch.object(adapter, "send", adapter.send),
        ):
            check_jsonschema_main.install_offline_retrieval({})
            anchored = resolver.create_retrieve_callable(
                parser_set=parsers,
                retrieval_uri=None,
                id_attribute="https://example.test/root.json",
                disable_cache=True,
            )
            unanchored = resolver.create_retrieve_callable(
                parser_set=parsers,
                retrieval_uri=None,
                id_attribute=None,
                disable_cache=True,
            )
        try:
            anchored("other.json")
        except unretrievable as error:
            refused.append(error.ref)
        assert refused == ["https://example.test/other.json"]
        unanchored("local.json")
        assert fallback_uris == ["local.json"]

    def test_accepted_drafts_match_jsonschema(self) -> None:
        """Dx accepts exactly the metaschemas jsonschema knows, minus draft-03."""
        jsonschema = importlib.import_module("jsonschema")
        metaschemas = (
            getattr(getattr(jsonschema, name), "META_SCHEMA", None)
            for name in dir(jsonschema)
        )
        known = {
            str(schema.get("$id", schema.get("id"))).rstrip("#")
            for schema in metaschemas
            if isinstance(schema, dict)
        }
        assert known - {DRAFT_03} == ACCEPTED


if __name__ == "__main__":
    unittest.main()
