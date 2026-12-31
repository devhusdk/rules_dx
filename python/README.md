# Python

Build, run and test Python code with rules_dx. The
[Python page](https://devhusdk.github.io/rules_dx/docs/languages/python.html)
lists setup, every rule and the tools dx runs.

## Dependencies

Add the package to `pyproject.toml` and run `dx generate --apply`. It writes
`uv.lock` if it is missing and adds the `pypi` hub (a repository with one target
per locked package) to `MODULE.bazel`:

```starlark
uv = use_extension("@rules_dx//python:extensions.bzl", "uv")
uv.declare_hub(hub_name = "pypi")
uv.project(
    hub_name = "pypi",
    lock = "//:uv.lock",
    pyproject = "//:pyproject.toml",
)
use_repo(uv, "pypi")
```

Imports resolve to `@pypi//<name>`. When the import name differs from the
package, `dx generate --apply` finds it in the locked wheels and writes the
mapping for you:

```starlark
# gazelle:resolve python markdown_it @pypi//markdown_it_py
# gazelle:resolve python google.auth @pypi//google_auth
```

Add the line yourself when the package has no wheel or two packages provide the
same module.

Wheels must run on glibc 2.28 and macOS 14.0. If a package only has newer ones,
raise the version in `.bazelrc`:

```text
common:linux --@@rules_py+//py:platform_version=2.39
```

A package without a fitting wheel is built from source.

### Move an existing project

Run `dx init --apply` in a project whose `pyproject.toml` has no `[project]`
table. dx writes one at the root from these files:

| Tool           | Files                                                         |
| -------------- | ------------------------------------------------------------- |
| setuptools     | `setup.py`, `setup.cfg`                                       |
| pip, pip-tools | `requirements*.txt`, `requirements*.in`, `requirements/*.txt` |
| Pipenv         | `Pipfile`, `Pipfile.lock`                                     |
| Poetry         | `pyproject.toml`, `poetry.lock`                               |
| PDM            | `pyproject.toml`, `pdm.lock`                                  |
| conda, pixi    | the PyPI packages in `environment.yml` and `pixi.toml`        |

It keeps old locked versions when they still fit. Development packages become
dependency groups and extras stay extras. When folders need incompatible
versions, dx makes a group for each set that fits and records it in
`[tool.dx.dep-group-folders]`. It names what it can't move, such as conda
packages, private index logins, or a folder such as `docs` whose requirements
fit no version for the Python dx runs. dx runs `setup.py` to read it, so only do this
with code you trust.

### Dependency groups

A program or test gets only the packages of its `dep_group`, which is a name in
`[dependency-groups]`. Every group also has the project `dependencies`. Without
the table there is one group, named after the project. An extra listed under
`[tool.uv]` `conflicts` belongs to no group: name it in one, such as
`gpu = ["shop[cuda]"]`.

`dx generate --apply` sets `dep_group` on each `python_binary`, `python_test` and
`python_bench` that has none, picking a group with everything the target imports.
To prefer a group for some folders (paths relative to `pyproject.toml`):

```toml
[tool.dx.dep-group-folders]
ads = ["src/ads"]
shared = ["src/mail", "src/shop"]
```

If no group fits, dx lists the missing packages and Bazel skips the target in
`//...`. A library builds, and gets
API docs, with each package from a group that has it; its `dep_group` only
affects `dx check`.

### Writing targets

Name each test file `test_*.py` and put it in a `tests/` folder. `dx generate`
fails on a `*_test.py` file, a `tests.py` or a `test_*.py` file outside `tests/`
that holds tests, and prints the `git mv` that moves it.

`python_test` runs pytest, so add `pytest` to your dependencies. To run a plain
`main` script, set `runner = "plain"`; `dx generate` does this for files that
call `unittest.main()` without importing pytest. A plain script with `test_*`
functions that nothing runs fails. A test file with no tests fails too.

Warnings fail a test, including one that plain pytest only lists, such as the
`ResourceWarning` of a file left open. To allow one warning, filter it in
`pyproject.toml` and run `dx generate --apply`:

```toml
[tool.pytest.ini_options]
filterwarnings = [
  "default::ResourceWarning",
  "default::pytest.PytestUnraisableExceptionWarning",
]
```

To allow one for a single target, set `interpreter_options`, such as
`["-Wdefault::DeprecationWarning"]`. To allow every warning of a target, set `warnings_as_errors = False` on it.
`tempfile` writes under `TEST_TMPDIR`.

`pytest-asyncio` warns until you name its fixture loop scope, so every test fails
until you add this under `[tool.pytest.ini_options]`:

```toml
asyncio_default_fixture_loop_scope = "function"
```

pytest reads the nearest `pytest.toml`, `pytest.ini`, `pyproject.toml`,
`tox.ini` or `setup.cfg`, and `dx generate` adds it to each test's `data`. Every
`pytest-*` package of the `dep_group` is included. If you also run `pytest`
outside dx, set `testpaths` so it skips the `bazel-*` links.

A test under `tests/` can open data files by path but can't change them, so copy
them to `tmp_path` first.

`importlib.metadata` sees your project when uv would install it (`[build-system]`
or `tool.uv.package = true`): `dx generate` adds a `project_metadata` target.
Re-run it after changing the name, version or entry points.

Each folder with an `__init__.py` gets one `python_library`, so add the file to
folders you import from. Folders that import each other in a circle are merged
into one library; `tests` folders and folders with their own `BUILD.bazel` stay
separate. Import `svc/lib/text.py` as `lib.text` (from the folder above the outermost
`__init__.py`) or as `svc.lib.text` (from the repository root).

For benchmarks use `python_bench` with `pytest-benchmark`
(`@pypi//pytest_benchmark` in `deps`). `dx bench` writes each to
`dx-bench.json` in seconds; `dx test` runs them once without measuring, and
`benchmark.stats` is `None` there.

### Type stubs

For a locked `<name>-stubs` or `types-<name>` package, `dx generate` adds it to
`deps` beside `<name>`, so `dx typecheck` reads its types:

```sh
uv add requests types-requests
```

It does so when every dependency group with the package has the stubs too.

### Django

The type checker needs `django-stubs` for `Model.objects` and other members
Django adds at run time:

```sh
uv add django django-stubs
```

Declare reverse relations yourself, such as
`choice_set: "models.QuerySet[Choice]"` on the model they point at.

`dx generate` reads the settings module from `manage.py` and adds it, your apps,
middleware, URLconf, migrations and commands to the `deps` of `manage_bin`. It
only sees names written as strings, so add anything else by hand. Add templates,
static files and tests next to `manage.py`:

```starlark
load("@rules_dx//python:defs.bzl", "python_library", "python_test")

python_library(
    name = "site",
    data = glob([
        "static/**",
        "templates/**",
    ]),
)

python_test(
    name = "django_test",
    srcs = ["manage.py"],
    args = ["test"],
    main = "manage.py",
    runner = "plain",
    deps = [":site"],
)
```

Add `":site"` to the `deps` of `manage_bin` too, then:

```sh
dx run //:manage_bin -- runserver
```

`dx test` runs `manage.py test` as one test. Keep each app's tests in
`<app>/tests/test_*.py`, with an `__init__.py` in `tests/`, and delete the
`tests.py` that `startapp` writes. `dx generate` adds those test packages to the
`deps` of `django_test`.
Without a `django_test`, `dx generate` writes a pytest target per test file,
which needs your settings; delete those when you add `django_test`.

### FastAPI

`dx generate` writes a `python_binary` for `app/main.py` when it starts the
server:

```python
import uvicorn
from fastapi import FastAPI

app = FastAPI()


if __name__ == "__main__":
    uvicorn.run(app, host="127.0.0.1", port=8000)
```

```sh
dx generate --apply
dx run //app:app_bin
```

Tests that use `TestClient` need no setup.

### Run a console script

With this in `pyproject.toml`:

```toml
[project.scripts]
shop = "shop.prices:main"
```

```sh
dx generate --apply
dx run //:shop
```

`dx generate` writes the target in the root `BUILD.bazel`:

```python
python_binary(
    name = "shop",
    entry_point = "shop.prices:main",
    ...
)
```

### Run a package

With a `demo/__main__.py`:

```sh
dx generate --apply
dx run //demo:__main___bin
```

If `__main__.py` uses relative imports, the target sets
`main_module = "demo.__main__"` so it runs like `python -m demo`.

### Protobuf and gRPC

Add `grpcio` to `pyproject.toml`. `dx generate` writes `python_grpc_library` for
a service only when your lock has it:

```starlark
load("@rules_dx//protobuf:defs.bzl", "protobuf_library")
load("@rules_dx//python:grpc.bzl", "python_grpc_library")
load("@rules_dx//python:proto.bzl", "python_proto_library")

protobuf_library(
    name = "greeter_proto",
    srcs = ["greeter.proto"],
)

python_proto_library(
    name = "greeter_py_proto",
    proto = ":greeter_proto",
)

python_grpc_library(
    name = "greeter_py_grpc",
    proto = ":greeter_proto",
    py_proto = ":greeter_py_proto",
)
```

Each `python_grpc_library` covers only the `.proto` files of its `proto`. `grpc`
names the `grpcio` target (default `@pypi//grpcio`).

The stubs need a `grpcio` at least as new as the `grpcio-tools` that made them.
If the import fails with `The grpc package installed is at version`, generate
with your own `grpcio-tools`:

1. Add `grpcio-tools` at the version of your `grpcio`, such as `1.74.0`:

   ```sh
   dx add --apply pypi:grpcio-tools 1.74.0
   ```

2. Add `tools/grpc_protoc.py`:

   ```python
   import sys

   from grpc_tools import protoc

   sys.exit(protoc.main(["protoc", *sys.argv[1:]]))
   ```

3. Add its target to `tools/BUILD.bazel`:

   ```starlark
   load("@rules_dx//python:defs.bzl", "python_binary")

   python_binary(
       name = "grpc_protoc",
       srcs = ["grpc_protoc.py"],
       visibility = ["//visibility:public"],
   )
   ```

   Run `dx generate --apply`. It finds the package that has `grpc_tools` and
   adds it to `deps`.

4. Name the target in your `.bazelrc`:

   ```text
   common --@rules_dx//config:python_grpc_protoc=//tools:grpc_protoc
   ```

Every `python_grpc_library` of the build uses that one tool.

### Node for jsii packages

Packages built with jsii, such as `aws-cdk-lib` and `constructs`, start `node`
when they are imported. Give the target the node that rules_dx pins:

```starlark
python_test(
    name = "app_test",
    srcs = ["app_test.py"],
    data = ["@rules_dx//javascript:node"],
    env = {"JSII_NODE": "$(rootpath @rules_dx//javascript:node)"},
    deps = ["@pypi//aws_cdk_lib"],
)
```

Without it the import fails with `No such file or directory: 'node'`, or uses
whatever `node` is on your machine. `python_binary` takes the same two lines.

## Quality

| Check     | Default tools                            |
| --------- | ---------------------------------------- |
| Format    | `ruff`                                   |
| Lint      | `ast_grep`, `pydoclint`, `ruff`, `typos` |
| Typecheck | `ty`                                     |

To change a `ruff` rule, edit `ruff.toml` at the workspace root; dx binds it.
See [Tool config files](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/quality-tools.md#tool-config-files).

- dx does not see file permissions, so the `ruff` rules `EXE001` and `EXE002`
  stay off.
- A root `ty.toml` replaces the shipped `ty` config. Start from a copy with `dx config override ty`. See [Configs you copy](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/config.md#configs-you-copy).
- `ast_grep` reports suppressions without a reason, such as `# noqa: F401`. See [Block lint suppressions](https://github.com/devhusdk/rules_dx/blob/main/docs/ast-grep.md).
- `pydoclint` checks numpy-style docstrings. Write types as in the signature (`count : int`, not `count : int, optional`).

To turn one off:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "python", lint = ["-pydoclint"])
```

### Run or turn off one check

```sh
dx lint //app:server
```

Use `dx format` or `dx typecheck` for the other checks. Turn a check off for a
target with the tag `no-format`, `no-lint` or `no-typecheck`. Each target also
declares `<name>.format`, `<name>.lint` and `<name>.typecheck`
(`<name>_bin.*` for `python_fuzz_test`), so don't reuse those names.

## Toolchain

rules_dx fetches Python 3.12. To use 3.13, name it in your root `MODULE.bazel`:

```starlark
python = use_extension("@rules_dx//python:extensions.bzl", "python")
python.toolchain(python_version = "3.13")
```

`requires-python` of every `pyproject.toml` must allow the version you use, or
packages are built from source. `dx init` adds the line above when your
projects don't allow 3.12. Only the root module's tag counts.

The tools rules_dx ships, such as ruff, keep running on 3.12.

## Packaging

### Native extensions

Build C and C++ extension modules with `python_extension`. This is
`ext/BUILD.bazel`, next to `ext/fast.cc`:

```starlark
load("@rules_dx//python:defs.bzl", "python_extension")

python_extension(
    name = "fast",
    srcs = ["fast.cc"],
    visibility = ["//visibility:public"],
)
```

Import it by its path, as in `from ext import fast`, then run
`dx generate --apply` to add the dependency.

It builds with the hermetic (Bazel-fetched) C++ toolchain: LLVM or GCC on Linux
x86_64 and arm64, clang-cl or cl.exe on Windows x86_64. On Windows, ship
`msvcp140` and `vcruntime140*` with your app.

### Rust modules

Run `dx generate --apply` in a project built with PyO3 and maturin. With
`module-name = "demo._native"`, it writes this in the `demo` package:

```starlark
python_extension(
    name = "_native",
    imports = [".."],
    library = "//:_native",
    pyi_srcs = ["_native.pyi"],
)
```

`library` takes the `rust_shared_library` for your crate and imports it as
`demo._native`. `demo` depends on it, and `dx typecheck` reads `_native.pyi`.

This needs maturin's standard mixed layout: `Cargo.toml` with a `cdylib` next
to `pyproject.toml`, and no `manifest-path`. For any other layout, write the
`python_extension` yourself.

On macOS, a PyO3 module also needs these linker flags on its
`rust_shared_library`:

```starlark
rustc_flags = select({
    "@platforms//os:macos": [
        "-Clink-arg=-undefined",
        "-Clink-arg=dynamic_lookup",
    ],
    "//conditions:default": [],
}),
```

### Runfiles

`python_binary` needs a runfiles directory, not just a manifest. On Windows
`.dx/bazelrc` turns it on.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
