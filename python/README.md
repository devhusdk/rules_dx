# Python

This directory helps you build, run and test Python code with rules_dx.
The [Python page](https://devhusdk.github.io/rules_dx/docs/languages/python.html) shows setup, every rule and the tools dx runs.

## Dependencies

Add the package to `pyproject.toml`, then run `dx generate --apply`. dx writes
`uv.lock` if it is missing, and adds the `pypi` hub to `MODULE.bazel`. A hub
is a Bazel repository that holds one target per locked package:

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

To add another package and refresh the lock:

```sh
dx add --apply pypi:requests
```

An import whose top-level module matches a package in `uv.lock` resolves to
`@pypi//<name>`. With another `hub_name`, it resolves to that hub.

When the import has another name, such as `markdown_it` from `markdown-it-py`,
`dx generate --apply` looks in the wheels that `uv.lock` lists. It then adds the
mapping to a `BUILD.bazel` file for you:

```starlark
# gazelle:resolve python markdown_it @pypi//markdown_it_py
```

When several locked packages share the top-level module, such as `google`, it
maps the first part of the name that only one of them has:

```starlark
# gazelle:resolve python google.auth @pypi//google_auth
# gazelle:resolve python google.cloud.storage @pypi//google_cloud_storage
```

Add the line yourself when the package has no wheel, or when several packages
have the same module.

dx picks wheels that run on glibc 2.28 and macOS 14.0, whatever the build
machine has. When a package only has wheels for a newer version, set that
version in `.bazelrc`:

```text
common:linux --@@rules_py+//py:platform_version=2.39
```

A package without a wheel that fits is built from its source distribution. A
Windows DLL that comes prebuilt with its PDB in there stays as it is.

### Move an existing project

Run `dx init --apply` in a project that has no `pyproject.toml` with a
`[project]` table yet. dx reads these files in every folder and writes one
`pyproject.toml` at the root:

| Tool           | Files                                                         |
| -------------- | ------------------------------------------------------------- |
| setuptools     | `setup.py`, `setup.cfg`                                       |
| pip, pip-tools | `requirements*.txt`, `requirements*.in`, `requirements/*.txt` |
| Pipenv         | `Pipfile`, `Pipfile.lock`                                     |
| Poetry         | `pyproject.toml`, `poetry.lock`                               |
| PDM            | `pyproject.toml`, `pdm.lock`                                  |
| conda, pixi    | the PyPI packages in `environment.yml` and `pixi.toml`        |

- dx keeps the versions of an old lock in `uv.lock` when they still fit.
- When the packages fit no later Python than the one dx runs, dx locks them for
  that one only and writes its range in `requires-python`.
- When the packages of some folders exclude each other on every Python, or no
  version of a package fits what each folder asks for, dx makes a dependency
  group for each set of folders that fits together, and lists the groups under
  `conflicts` in `[tool.uv]`. Such a group also holds the development packages
  and extras of its folders. dx writes which folder belongs to which group in
  `[tool.dx.dep-group-folders]`.
- Development packages become dependency groups. Extras stay extras.
- dx names what it can't move, such as conda packages, scripts and the login of
  a private package index, and says what to do about it.
- dx runs `setup.py` to read it. Run the import only on code you trust.

### Dependency groups

A program or a test gets only the packages of the group that its `dep_group`
names. The groups are the names in `[dependency-groups]` of `pyproject.toml`,
and each also has the project's own `dependencies` and what its extras in
`[project.optional-dependencies]` need. Without that table there is one group
with the name of the project.

An extra that you list under `conflicts` in `[tool.uv]` is in no group. Name it in
the group that needs it, such as `gpu = ["shop[cuda]"]` in the project `shop`.

`dx generate --apply` writes the `dep_group` of each `python_binary`,
`python_test` and `python_bench` that has none, also of those you wrote yourself. It takes the
group that has all the packages the target uses. When several do, it takes the
group you name for the folder, else the one with the most packages:

```toml
[tool.dx.dep-group-folders]
ads = ["src/ads"]
shared = ["src/mail", "src/shop"]
```

The folders are relative to `pyproject.toml`, and also count for the folders in
them. A group you wrote stays, unless no project has it any more. When no group
fits, dx prints which packages are missing. Bazel skips such a target in
`//...`. Put the packages in one group, then run dx again.

The `dep_group` of a `python_library` only tells `dx check` which packages to
check it with. A program that uses the library picks its own. dx writes one when
you name a group for the folder. Without one, `dx check` takes each package from
the first group, by name, that has it. `dx check` skips a library when its group
lacks a package that the library or one of its `deps` uses.

### Writing targets

`python_test` runs pytest by default, so pytest must be in your project
dependencies. To run a `main` script instead, set `runner = "plain"`.
A plain script fails when it defines a `test_*` function, a `TestCase` or a
`Test*` class that nothing in the file names or could find, such as an imported
runner. Drop `runner = "plain"` to run such a test with pytest.
The check stays silent when the rest of the file uses anything imported, even a
`ROOT = Path(...)` constant, a `-> Path` annotation on a helper or
`sys.exit(0)`: a forgotten test in such a script is not reported.
`dx generate` sets `runner = "plain"` for a test file that calls
`unittest.main()`, does not import `pytest`, and defines no bare `test`
functions. Every other test gets `@pypi//pytest`. With either runner,
`tempfile` writes under `TEST_TMPDIR`.

If you also run `pytest` without dx, name your test folders. Otherwise pytest
collects the tests of every package through the `bazel-*` links:

```toml
[tool.pytest.ini_options]
testpaths = ["app"]
```

A test file that skips itself, or that `collect_ignore` names, passes. A file
without tests fails.

pytest reads its settings from the nearest `pytest.toml` or `pytest.ini` above
the test, or from a `pyproject.toml`, `tox.ini` or `setup.cfg` with a pytest
section. `dx generate` makes a `pytest_config` target for that file and adds it
to the `data` of each `python_test` under it that runs pytest.

`dx generate` finds dependencies by their imports. A test uses a pytest plugin
through a fixture, a marker or a setting such as `timeout`, so dx does not find
it. Add the plugin to `deps` yourself. Without `# keep`, the next
`dx generate --apply` removes it:

```starlark
deps = [
    "@pypi//pytest",
    "@pypi//pytest_mock",  # keep
    "@pypi//pytest_timeout",  # keep
]
```

A pytest test under a `tests` or `test` folder gets each package below it that
has data files, so it can open them by path. A test can't change the files in
`data`. Copy them to `tmp_path` and change the copy:

```python
import shutil
from pathlib import Path


def test_write(tmp_path: Path) -> None:
    files = shutil.copytree(Path(__file__).parent / "files", tmp_path / "files")
    (files / "a.txt").write_text("two")
```

`importlib.metadata` finds your own project the same way as after `uv sync`.
This needs a project that uv installs: it has a `[build-system]` table or
`tool.uv.package = true`. `dx generate` then makes a `project_metadata` target
with the name, version and entry points from `pyproject.toml`. Run it again
after you change them. A version that is `dynamic` reads as `0.0.0`.

Each folder with an `__init__.py` gets one `python_library` with its files. Add
the file to a folder that other code imports: `from tools.hosts import load`
needs `tools/__init__.py`. When
folders of a package import each other in a circle, the top folder of the
package gets one library with all their files. A test beside such files is named
after its folder too, such as `json_test_tag`. These folders keep their own
targets:

- a folder named `tests` or `test`, with everything below it
- a folder with its own `BUILD.bazel` file

A package that has a `conftest.py` in another subfolder stays split. dx then
names the dependency that it leaves out.

`python_test` runs the interpreter with `-Werror`, so a warning fails the
test. On one target, set `warnings_as_errors = False` to allow warnings.
Across the build, set:

```text
common --@rules_dx//config:warnings_as_errors=false
```

`python_bench` is a `python_test` for `dx bench`. List `pytest-benchmark` in
your project dependencies and `@pypi//pytest_benchmark` in `deps`.
`dx generate --apply` sets `dep_group` to the group that has it. Each benchmark becomes one row of
`dx-bench.json`, in seconds.

`dx test` runs each benchmark once and measures nothing, so `benchmark.stats` is
`None` there. It also runs the tests in the file that do not use `benchmark`;
`dx bench` skips them.

### Django

`dx generate` finds what your code imports. Django also loads your settings,
apps, migrations and middleware by the names in `settings.py`. List those once,
in a library next to `manage.py`:

```starlark
load("@rules_dx//python:defs.bzl", "python_binary", "python_library", "python_test")

python_library(
    name = "site",
    data = glob([
        "static/**",
        "templates/**",
    ]),
    deps = [
        ":manage",
        "//accounts",
        "//accounts/migrations",
        "//config",
        "@pypi//whitenoise",
    ],
)

python_binary(
    name = "manage_bin",
    dep_group = "dev",
    main = "manage.py",
    deps = [":site"],
)

python_test(
    name = "django_test",
    srcs = ["manage.py"],
    args = ["test"],
    dep_group = "dev",
    main = "manage.py",
    runner = "plain",
    deps = [":site"],
)
```

- `//config` is the folder with `settings.py`. `dep_group` is the name that
  `dx generate` wrote on `manage_bin`.
- List each app and its `migrations` folder. Without the migrations, Django
  reports `no such table`.
- List each package that only `INSTALLED_APPS` or `MIDDLEWARE` names.

Run the server with `dx run //:manage_bin -- runserver`.

`dx test` runs `manage.py test`, and counts it as one test. Django finds the
tests in each app itself, so in the folders below `django_test` a `tests.py`
stays in the library of its app. If a warning stops the tests, set
`warnings_as_errors = False` on `django_test`.

Without a `django_test`, `dx generate` writes a pytest target for each `tests.py`
with tests in it, and these need your settings. When you add `django_test`
later, delete those targets and run `dx generate --apply` again.

### FastAPI

`dx generate` writes a `python_binary` for `app/main.py`, but that file only
defines the app. The program then ends at once with exit code 0. Start the
server in the file:

```python
import uvicorn
from fastapi import FastAPI

app = FastAPI()


if __name__ == "__main__":
    uvicorn.run(app, host="127.0.0.1", port=8000)
```

Then add the import to `deps` and run it:

```sh
dx generate --apply
dx run //app:app_bin
```

Tests that use `TestClient` need no setup.

### Run a package

These steps give you a target that starts the package `demo` as
`python -m demo` does:

1. In `demo/__main__.py`, import with the full package name, such as
   `from demo.main import greet`. A relative import, such as
   `from .main import greet`, stops with `ImportError`.
2. Run `dx generate --apply`. If the package has a `main.py`, dx writes a
   `python_binary` named `demo_bin` for it, also when `main.py` is only a
   library. Set its `main` to `__main__.py` in `demo/BUILD.bazel`:

   ```starlark
   python_binary(
       name = "demo_bin",
       imports = [".."],
       main = "__main__.py",
       deps = [":demo"],
   )
   ```

   Delete the binary `__main___bin` if dx wrote one too.

3. Run `dx run //demo:demo_bin`.

`dx generate --apply` keeps your change. It prints that `main.py` gets no
`python_binary`, which is what you want here. In a package without a `main.py`,
skip the change and run `dx run //demo:__main___bin`.

### Protobuf and gRPC

`python_proto_library` generates the Python module of a `protobuf_library`.
`python_grpc_library` generates the client and server stubs of the services in
a `protobuf_library`. The `protobuf_library` can be in any package. Add `grpcio` to
`pyproject.toml`, then:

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

- It generates stubs for the `.proto` files of `proto` only. Give each
  `protobuf_library` with a service its own `python_grpc_library`.
- `grpc` names the `grpcio` target. The default is `@pypi//grpcio`. In a folder with its
  own `pyproject.toml`, `dx generate` writes the target of that folder.

The stubs need a `grpcio` at least as new as the `grpcio-tools` that
generated them. With an older one, the import fails with
`The grpc package installed is at version`. Then generate the stubs with your
own `grpcio-tools`:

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
   # gazelle:resolve python grpc_tools @pypi//grpcio_tools

   load("@rules_dx//python:defs.bzl", "python_binary")

   python_binary(
       name = "grpc_protoc",
       srcs = ["grpc_protoc.py"],
       visibility = ["//visibility:public"],
       deps = ["@pypi//grpcio_tools"],
   )
   ```

   The first line tells `dx generate` which package has `grpc_tools`.

4. Name the target in your `.bazelrc`:

   ```text
   common --@rules_dx//config:python_grpc_protoc=//tools:grpc_protoc
   ```

Every `python_grpc_library` of the build uses that one tool.

## Quality

| Check     | Default tools                            |
| --------- | ---------------------------------------- |
| Format    | `ruff`                                   |
| Lint      | `ast_grep`, `pydoclint`, `ruff`, `typos` |
| Typecheck | `ty`                                     |

To change a `ruff` rule, edit `ruff.toml` at the workspace root; dx binds it.
See [Tool config files](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/quality-tools.md#tool-config-files).

- `ty` uses the `ty.toml` at the workspace root instead of the config rules_dx ships. To start from a copy of the shipped rules, run `dx config override ty`. See [Configs you copy](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/config.md#configs-you-copy).
- `ast_grep` reports comments that turn a check off without a reason, such as `# noqa: F401`. See [Block lint suppressions](https://github.com/devhusdk/rules_dx/blob/main/docs/ast-grep.md).
- `pydoclint` compares numpy-style docstrings with the code: arguments, return values and exceptions. Write a type as in the signature, such as `count : int`, not `count : int, optional`. It does not check docstrings in another style.

To turn one of them off, remove it in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "python", lint = ["-pydoclint"])
```

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:server
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Python target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. For `python_fuzz_test`, they start with `<name>_bin`
instead of `<name>`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## Toolchain

rules_dx fetches its own Python. To name the version in your root
`MODULE.bazel`:

```starlark
python = use_extension("@rules_dx//python:extensions.bzl", "python")
python.toolchain(python_version = "3.12")
```

Python 3.12 is the only version that rules_dx pins. Set `requires-python` in
`pyproject.toml` so that it allows 3.12, such as `">=3.12"`, and lock again.
With `">=3.13"`, `uv.lock` has no wheels for 3.12, and dx tries to build the
packages from source.

A version rules_dx does not pin fails and lists the pinned ones. Only the one
`python.toolchain` tag of the root module counts. A tag in a dependency's `MODULE.bazel`
is ignored.

## Packaging

### Native extensions

Build C and C++ extension modules with `python_extension`:

```starlark
load("@rules_dx//python:defs.bzl", "python_extension")

python_extension(
    name = "fast",
    srcs = ["fast.cc"],
)
```

`dx generate` does not know which module the extension provides. Name it in the
root `BUILD.bazel` file, here for an extension in the folder `ext`:

```starlark
# gazelle:resolve python fast //ext:fast
```

Then run `dx generate --apply`. It adds the extension to the `deps` of each
target that has `import fast`.

The extension builds with the hermetic C++ toolchain, and the hermetic
interpreter imports it. Hermetic means Bazel fetches a pinned copy, so
nothing comes from the host. These compiler and platform pairs build it:

| Compiler | Platform                  |
| -------- | ------------------------- |
| LLVM     | linux_x86_64, linux_arm64 |
| GCC      | linux_x86_64, linux_arm64 |
| clang-cl | windows_x86_64            |
| cl.exe   | windows_x86_64            |

Any other pair fails at analysis, the step where Bazel reads BUILD files
before it runs anything. On Windows the extension links the dynamic CRT, so
an app that ships it must also ship `msvcp140` and `vcruntime140*` from
the hermetic MSVC runtime.

### Rust modules

`dx generate` writes a `rust_shared_library` for a PyO3 module that you build
with maturin, but does not connect it to your Python package. The import stops
with `ModuleNotFoundError`. Connect them yourself in the `BUILD.bazel` file of
the Python package. This example is for `module-name = "demo._native"`:

```starlark
load("@rules_dx//python:defs.bzl", "python_library")

genrule(
    name = "native_module",
    srcs = ["//:_native"],
    outs = ["_native.so"],
    cmd = "cp $(SRCS) $@",
)

python_library(
    name = "demo",
    srcs = [
        "__init__.py",
        "main.py",
    ],
    data = [
        ":native_module",
        "//:_native",
    ],
    imports = [".."],
    pyi_srcs = ["_native.pyi"],
    visibility = ["//visibility:public"],
)
```

- The `genrule` copies the Rust library to the file name that Python looks for.
  These lines work on Linux.
- `data` also lists the Rust library itself, because the copy needs the C++
  runtime that comes with it.
- `pyi_srcs` lists the type stub, so `dx typecheck` knows the functions of the
  module.

`dx generate --apply` keeps these lines.

### Runfiles

`python_binary` needs a runfiles directory; a runfiles manifest alone is not
enough. On Windows, `.dx/bazelrc` turns the directory on.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
