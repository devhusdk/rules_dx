# Tutorial

This tutorial takes you from an empty directory to a passing `dx test` on
Linux x86_64. You need `git` and `curl`. Every other tool comes through
Bazel.

## Install

Install Bazelisk as `bazel`. It downloads the Bazel version a project asks
for. Install the `dx` shim from the latest release as `dx`. It downloads the
`dx` version a project asks for.

```sh
mkdir -p ~/.local/bin
curl -fsSL -o ~/.local/bin/bazel https://github.com/bazelbuild/bazelisk/releases/latest/download/bazelisk-linux-amd64
curl -fsSL -o ~/.local/bin/dx https://github.com/devhusdk/rules_dx/releases/latest/download/dx-shim-linux-x86_64
chmod +x ~/.local/bin/bazel ~/.local/bin/dx
```

Put `~/.local/bin` on your `PATH` and open a new shell. Check that
`dx --help` prints the commands. The first `dx` command downloads `dx` itself,
so it takes longer than the next ones.

## Start a workspace

```sh
dx init --apply my-app
cd my-app
```

`dx init --apply my-app` creates the `my-app` directory and makes it a
Bazel workspace: a directory with a `MODULE.bazel` file. That file declares
a module, the unit Bazel builds and other modules depend on. It depends on
`rules_dx`, which Bazel downloads from the GitHub release. Init also
writes `.bazelversion`, `.gitignore`, and CI and editor files.

To choose your agent tools and CI provider yourself, run `dx init my-app`
instead. It asks, and shows the files before it writes them.

Init then starts Bazel, which downloads itself and its dependencies. The first
time, this can take several minutes. Init also prints `next:` lines about local
tools and GitHub settings. Leave them for now: [Set up CI](#set-up-ci) covers
GitHub.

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

Create `hello/hello_test.py`.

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

You do not write the `BUILD.bazel` yourself. Let `dx` write it from your
sources and imports.

```sh
dx generate --apply
```

`hello/BUILD.bazel` now lists targets. A target is one thing Bazel can build
or test, such as a library or a test. A label names it, like
`//hello:hello_test`: the package path after `//`, then the target name after
`:`. `//...` means every target in the workspace.

## Build and test

```sh
dx build //...
dx test //...
```

The test passes. Run `dx test //...` again and it prints `(cached) PASSED`:
nothing it reads has changed, so Bazel reuses the last result.

## Fix problems

`dx check` runs generate, format, lint and typecheck. With no scope, or with
`//...`, it also runs every test. `--apply` writes the fixes the tools can
make, then checks again and reports what is left. It runs no tests.

```sh
dx check --apply //...
```

## Add a second package

Make a `greeter` package that depends on `hello`.

```sh
mkdir greeter
```

Create `greeter/greeter.py`.

```python
"""Greets everyone."""

from hello import greet


def greet_all(names: list[str]) -> list[str]:
    """Return one greeting per name."""
    return [greet(name) for name in names]
```

Create `greeter/greeter_test.py`.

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
pull request and on every push to `main`. Create an empty repository on GitHub.
Then commit your files and push them, with the URL of your repository in place
of the one below.

```sh
git init -b main
git add .
git commit -m "Start my-app"
git remote add origin https://github.com/YOUR-NAME/my-app.git
git push -u origin main
```

If you set `init.defaultBranch` in git, `dx init` wrote that branch name into
`.github/workflows/ci.yml`. Use it in place of `main`.

Commit everything that `git add .` picks up. CI needs the files `dx` wrote,
such as `.dx/bazelrc` and `MODULE.bazel.lock`.

The push starts the `ci` workflow. Open the Actions tab of your repository to
watch it. The `dx / dx-ci (aggregate)` check has the overall result.
[GitHub CI](github-ci.md) shows the repository settings to make next.

## Next steps

- [Bazel for dx users](bazel-for-dx-users.md): the Bazel words and messages
  you will meet next.
- [Command reference](cli/commands/README.md): every `dx` command and flag.
- [Adopting rules_dx in an existing Bazel repo](adopting-existing-bazel.md).
- [Examples](https://github.com/devhusdk/rules_dx/blob/main/examples/README.md).
