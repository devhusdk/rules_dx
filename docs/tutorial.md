# Tutorial

This tutorial takes you from an empty directory to a passing `dx test` on
Linux x86_64. You need `git` and `curl`; everything else comes through Bazel.

## Install

Install Bazelisk as `bazel` and the `dx` shim as `dx`. Each downloads the
version a project asks for.

```sh
mkdir -p ~/.local/bin
curl -fsSL -o ~/.local/bin/bazel https://github.com/bazelbuild/bazelisk/releases/latest/download/bazelisk-linux-amd64
curl -fsSL -o ~/.local/bin/dx https://github.com/devhusdk/rules_dx_prebuilts/releases/download/v0.0.1/dx-shim-linux-x86_64
chmod +x ~/.local/bin/bazel ~/.local/bin/dx
```

Put `~/.local/bin` on your `PATH`, open a new shell and run `dx --help`. The
first `dx` command downloads `dx`, so it is slower than the next ones.

## Start a workspace

```sh
dx init --apply my-app
cd my-app
```

This creates `my-app` with a `MODULE.bazel` file, which makes it a Bazel
module, plus `.bazelversion`, `.gitignore`, CI and editor files. To pick agent
tools and CI provider yourself, run `dx init my-app` and answer its questions.

The first run downloads Bazel and can take several minutes. Ignore the `next:`
lines for now; [Set up CI](#set-up-ci) covers GitHub.

## Add a hello package

A package is a directory with a `BUILD.bazel`. Make one called `hello`.

```sh
mkdir hello
```

Create `hello/hello.py`.

```python
"""Greeting helper."""


def greet(name: str) -> str:
    """Return a greeting for name."""
    return f"Hello, {name}!"
```

Import a module by its file name: `hello/hello.py` is `hello`.

Tests go in a `tests` folder, in files named `test_*.py`.

```sh
mkdir hello/tests
```

Create `hello/tests/test_hello.py`.

```python
"""Tests for the greeting helper."""

import unittest

from hello import greet


class GreetTest(unittest.TestCase):
    """Greeting cases."""

    def test_greet(self) -> None:
        """Greet the world."""
        assert greet("world") == "Hello, world!"


if __name__ == "__main__":
    unittest.main()
```

Let `dx` write the `BUILD.bazel` from your sources and imports:

```sh
dx generate --apply
```

`hello/BUILD.bazel` and `hello/tests/BUILD.bazel` now list targets, the things
Bazel can build or test. A label names one: `//hello/tests:test_hello` is the
target `test_hello` in `hello/tests`.
`//...` means every target in the workspace.

## Build and test

```sh
dx build //...
dx test //...
```

Run `dx test //...` again and it prints `(cached) PASSED`: nothing changed, so
Bazel reuses the result.

## Fix problems

`dx check` generates, formats, lints and typechecks, and with no scope or
`//...` also runs every test. `--apply` writes the fixes it can and reports
what is left, without running tests.

```sh
dx check --apply //...
```

## Add a second package

Make a `greeter` package that depends on `hello`.

```sh
mkdir -p greeter/tests
```

Create `greeter/greeter.py`.

```python
"""Greets everyone."""

from hello import greet


def greet_all(names: list[str]) -> list[str]:
    """Return one greeting per name."""
    return [greet(name) for name in names]
```

Create `greeter/tests/test_greeter.py`.

```python
"""Tests for greet_all."""

import unittest

from greeter import greet_all


class GreeterTest(unittest.TestCase):
    """Cases for greet_all."""

    def test_greet_all(self) -> None:
        """Greet one name."""
        assert greet_all(["a"]) == ["Hello, a!"]


if __name__ == "__main__":
    unittest.main()
```

```sh
dx generate --apply
dx test //...
```

## Set up CI

`dx init` wrote a GitHub Actions workflow that runs the same checks on every
pull request and push to `main`. Create an empty repository on GitHub, then
push, with your own URL:

```sh
git init -b main
git add .
git commit -m "Start my-app"
git remote add origin https://github.com/YOUR-NAME/my-app.git
git push -u origin main
```

If you set `init.defaultBranch` in git, `dx init` used that branch name in
`.github/workflows/ci.yml`; use it instead of `main`. Commit everything
`git add .` picks up.

Watch the run in the Actions tab. The `dx / dx-ci (aggregate)` check is the
overall result. [GitHub CI](github-ci.md) shows which repository settings to
make next.

## Next steps

- [Bazel for dx users](bazel-for-dx-users.md): the Bazel words and messages
  you will meet next.
- [Command reference](cli/commands/README.md): every `dx` command and flag.
- [Adopting rules_dx in an existing Bazel repo](adopting-existing-bazel.md).
- [Examples](https://github.com/devhusdk/rules_dx/blob/main/examples/README.md).
