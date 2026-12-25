"""Finds the tests of a Python file that nothing runs when the file runs as a script."""

import ast
from collections.abc import Iterator

type _Function = ast.FunctionDef | ast.AsyncFunctionDef
type _Definition = _Function | ast.ClassDef

_FUNCTION = (ast.FunctionDef, ast.AsyncFunctionDef)
_DEFINITION = (*_FUNCTION, ast.ClassDef)
_MODULE_NAMESPACE = ("dir", "globals", "locals", "vars")
_RUN_EVERY_TEST = ("__main__", "pytest.main")
_RUN_UNITTEST = ("unittest.TextTestRunner", "unittest.main")


def _module_definitions(module: ast.Module) -> dict[str, list[_Definition]]:
    """Return the functions and classes the module itself binds, by name, also those in an if, try, with or loop."""
    found: dict[str, list[_Definition]] = {}
    pending: list[ast.AST] = [module]
    while pending:
        node = pending.pop()
        if isinstance(node, _DEFINITION):
            found.setdefault(node.name, []).append(node)
        elif not isinstance(node, ast.expr):
            pending.extend(ast.iter_child_nodes(node))
    return found


def _imported_names(module: ast.Module) -> dict[str, str]:
    """Return the full dotted name behind each name an import binds."""
    names = {}
    for node in ast.walk(module):
        if isinstance(node, ast.Import):
            for alias in node.names:
                if alias.asname is None:
                    top = alias.name.partition(".")[0]
                    names[top] = top
                else:
                    names[alias.asname] = alias.name
        elif isinstance(node, ast.ImportFrom):
            for alias in node.names:
                bound = alias.name if alias.asname is None else alias.asname
                names[bound] = f"{node.module}.{alias.name}"
    return names


class _Script:
    """The code of a script that runs, followed from its module level through the names it uses."""

    def __init__(self, module: ast.Module) -> None:
        self._definitions = _module_definitions(module)
        self._imported = _imported_names(module)
        self._reached: set[str] = set()
        self._pending: list[ast.AST] = [module]
        self._unittest_cases = [
            name for name in self._definitions if self._is_test_case(name, set())
        ]

    def unrun_tests(self) -> list[str]:
        """Return the names of the tests the running code never gets to, in source order."""
        while self._pending:
            node = self._pending.pop()
            if isinstance(node, _DEFINITION) and node in self._definitions.get(
                node.name, []
            ):
                self._define(node)
            else:
                self._use(node)
                self._pending.extend(ast.iter_child_nodes(node))
        unrun = [
            (nodes[0].lineno, name)
            for name, nodes in self._definitions.items()
            if name not in self._reached and self._is_test(name)
        ]
        return [name for _, name in sorted(unrun)]

    def _dotted(self, node: ast.AST) -> str:
        """Return the full dotted name node spells, or empty when it is not a plain name."""
        if isinstance(node, ast.Name):
            return self._imported.get(node.id, node.id)
        if isinstance(node, ast.Attribute) and (owner := self._dotted(node.value)):
            return f"{owner}.{node.attr}"
        return ""

    def _is_test_case(self, name: str, seen: set[str]) -> bool:
        """Return whether name is a class below a TestCase."""
        if name in seen:
            return False
        bases = [
            self._dotted(base)
            for node in self._definitions.get(name, [])
            if isinstance(node, ast.ClassDef)
            for base in node.bases
        ]
        return any(
            base.endswith("TestCase") or self._is_test_case(base, seen | {name})
            for base in bases
        )

    def _is_test(self, name: str) -> bool:
        """Return whether pytest or unittest would collect the definition called name."""
        return name in self._unittest_cases or any(
            name.startswith("test_")
            if isinstance(node, _FUNCTION)
            else name.startswith("Test") and any(_test_methods(node))
            for node in self._definitions[name]
        )

    def _define(self, node: _Definition) -> None:
        """Follow what runs when node is defined, without its function bodies."""
        self._pending.extend(node.decorator_list)
        if any(self._is_own_decorator(item) for item in node.decorator_list):
            self._reach([node.name])
        if isinstance(node, ast.ClassDef):
            self._pending.extend(node.bases)
            self._pending.extend(node.keywords)
            self._pending.extend(
                item for item in node.body if not isinstance(item, _DEFINITION)
            )
        else:
            self._pending.append(node.args)

    def _is_own_decorator(self, node: ast.expr) -> bool:
        """Return whether the file itself makes the decorator, which then holds the test to run it."""
        while isinstance(node, (ast.Attribute, ast.Call)):
            node = node.value if isinstance(node, ast.Attribute) else node.func
        return isinstance(node, ast.Name) and node.id not in self._imported

    def _reach(self, names: list[str]) -> None:
        """Follow the bodies of the definitions called names, once."""
        for name in names:
            if name in self._definitions and name not in self._reached:
                self._reached.add(name)
                for node in self._definitions[name]:
                    self._pending.extend(node.body)

    def _use(self, node: ast.AST) -> None:
        """Reach every definition that running node can call."""
        name = self._dotted(node)
        if name in _RUN_EVERY_TEST or self._reads_module_namespace(node):
            self._reach(list(self._definitions))
        elif name in _RUN_UNITTEST:
            self._reach([*self._unittest_cases, "load_tests"])
        elif isinstance(node, ast.Name) and isinstance(node.ctx, ast.Load):
            self._reach([node.id])

    def _reads_module_namespace(self, node: ast.AST) -> bool:
        """Return whether node looks the module's own names up at run time."""
        if isinstance(node, ast.Call):
            return not node.args and self._dotted(node.func) in _MODULE_NAMESPACE
        return (
            isinstance(node, ast.Subscript)
            and self._dotted(node.value) == "sys.modules"
            and ast.unparse(node.slice) in ("__name__", "'__main__'")
        )


def _test_methods(node: ast.ClassDef) -> Iterator[_Function]:
    """Yield the methods of node that pytest runs as tests."""
    for item in node.body:
        if isinstance(item, _FUNCTION) and item.name.startswith("test_"):
            yield item


def unrun_tests(source: bytes) -> list[str]:
    """Return the names of the tests in source that running it as a script never calls or hands to a test framework."""
    return _Script(ast.parse(source)).unrun_tests()
