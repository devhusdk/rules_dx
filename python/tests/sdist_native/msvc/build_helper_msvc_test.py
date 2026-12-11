"""The sdist build helper drives cl.exe through the environment, not GNU vars."""

import importlib.util
import os
import shutil
import subprocess
import sys
import tempfile
from collections.abc import Callable
from pathlib import Path
from types import ModuleType
from typing import cast
from unittest import mock

MARKER = "__EXECROOT__"
EXECROOT = "/exec/root"
WORKTREE_ROOT_SLACK = 20
WHEEL_ONE = "bazel-out/a/bin/one.whl"
WHEEL_TWO = "bazel-out/a/bin/two.whl"
PARENT_WORKSPACE = "[workspace]\nmembers = []\n"
PACKAGE_MANIFEST = (
    '[package]\nname = "pkg"\nversion = "0.1.0"\nedition = "2021"\n\n'
    '[lib]\npath = "lib.rs"\n'
)


def load_module(name: str, path: Path) -> ModuleType:
    """Load the Python file at path as a module called name.

    Parameters
    ----------
    name
        The module name to register the spec under.
    path
        The Python source file to execute.

    Returns
    -------
    ModuleType
        The executed module.

    """
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def load_helper() -> ModuleType:
    """Load the build helper named by BUILD_HELPER."""
    return load_module("build_helper", Path(os.environ["BUILD_HELPER"]).absolute())


def helper_function(helper: ModuleType, name: str) -> Callable[..., object]:
    """Return the helper's underscore-prefixed function called name.

    The functions under test are the helper's private implementation, which
    the patched upstream tool exposes only under underscore names.

    Parameters
    ----------
    helper
        The loaded build helper.
    name
        The function name without its leading underscore.

    Returns
    -------
    Callable[..., object]
        The function, to be called by the typed wrappers below.

    """
    return cast("Callable[..., object]", getattr(helper, f"_{name}"))


def compiler_env(helper: ModuleType, tmp: str) -> dict[str, str]:
    """Return the helper's cl.exe build environment for the given scratch dir."""
    function = helper_function(helper, "compiler_env")
    return cast("dict[str, str]", function(tmp, MARKER, msvc=True))


def worktree_root(helper: ModuleType, wheel: str) -> str:
    """Return the helper's short worktree root for the wheel output path."""
    function = helper_function(helper, "msvc_worktree_root")
    return cast("str", function(wheel))


def is_clang_cl(helper: ModuleType, compiler: str) -> bool:
    """Return whether the helper treats compiler as clang-cl."""
    function = helper_function(helper, "is_clang_cl")
    return cast("bool", function(compiler))


def clang_cl_env(helper: ModuleType, env: dict[str, str], tmp: str) -> None:
    """Have the helper rewrite env for clang-cl using tmp as scratch space."""
    function = helper_function(helper, "clang_cl_env")
    function(env, tmp)


def check_msvc_env(helper: ModuleType) -> None:
    """Check that GNU-style compiler variables do not leak into cl.exe builds."""
    ambient = {
        "CC": "gcc",
        "CXX": "g++",
        "CPP": "cpp",
        "AR": "ar",
        "LDSHARED": "gcc -shared",
        "LDCXXSHARED": "g++ -shared",
        "INCLUDE": MARKER + "/sdk/include",
    }
    with tempfile.TemporaryDirectory() as tmp, mock.patch.dict(os.environ, ambient):
        env = compiler_env(helper, tmp)
    for key in ambient:
        if key != "INCLUDE":
            assert key not in env, key + " leaked into the cl.exe build"
    assert env["DISTUTILS_USE_SDK"] == "1"
    assert env["MSSdk"] == "1"
    assert env["INCLUDE"] == f"{Path.cwd()}/sdk/include", env["INCLUDE"]
    for arch in ("X86_64", "AARCH64"):
        key = f"CARGO_TARGET_{arch}_PC_WINDOWS_MSVC_LINKER"
        assert env[key] == "rust-lld", env.get(key)


def worktree_roots(helper: ModuleType, execroot: Path, tmp: Path) -> list[str]:
    """Return the worktree roots of both wheels, then the first again.

    Parameters
    ----------
    helper
        The loaded build helper.
    execroot
        The directory the action runs in.
    tmp
        The directory the action's temp files go to.

    Returns
    -------
    list[str]
        The roots for WHEEL_ONE, WHEEL_TWO and WHEEL_ONE.

    """
    cwd = Path.cwd()
    os.chdir(execroot)
    try:
        with mock.patch.object(tempfile, "tempdir", str(tmp)):
            return [worktree_root(helper, w) for w in (WHEEL_ONE, WHEEL_TWO, WHEEL_ONE)]
    finally:
        os.chdir(cwd)


def check_worktree_root(helper: ModuleType) -> None:
    """Check that the worktree root is short, stable, distinct per wheel and outside a Cargo workspace."""
    cargo = str(Path(os.environ["CARGO"]).absolute())
    with tempfile.TemporaryDirectory() as base:
        execroot = Path(base, "execroot")
        tmp = Path(base, "tmp")
        execroot.mkdir()
        tmp.mkdir()
        (execroot / "Cargo.toml").write_text(PARENT_WORKSPACE, encoding="utf-8")
        root, other, again = worktree_roots(helper, execroot, tmp)
        package = Path(root, "w", "pkg")
        package.mkdir(parents=True)
        (package / "Cargo.toml").write_text(PACKAGE_MANIFEST, encoding="utf-8")
        (package / "lib.rs").write_text("", encoding="utf-8")
        result = subprocess.run(
            [
                cargo,
                "metadata",
                "--format-version=1",
                "--no-deps",
                "--offline",
                "--manifest-path",
                str(package / "Cargo.toml"),
            ],
            env={**os.environ, "CARGO_HOME": base},
            capture_output=True,
            text=True,
            check=False,
        )
        assert result.returncode == 0, result.stderr
        assert len(root) <= len(str(tmp)) + WORKTREE_ROOT_SLACK, root
        assert root == again
        assert root != other


def remap_rust_paths(helper: ModuleType, env: dict[str, str], tmp: str) -> None:
    """Have the helper wrap env's RUSTC to map EXECROOT out of embedded paths."""
    function = helper_function(helper, "remap_rust_paths")
    function(env, tmp, EXECROOT)


def check_rustc_remap(helper: ModuleType) -> None:
    """Check that rustc gets the remap flag, through rustflags on Windows."""
    echo = shutil.which("echo")
    assert echo is not None
    flag = f"--remap-path-prefix={EXECROOT}=."
    with tempfile.TemporaryDirectory() as tmp:
        env = {"RUSTC": echo}
        remap_rust_paths(helper, env, tmp)
        if os.name == "nt":
            assert env == {"RUSTC": echo}, env
        else:
            result = subprocess.run(
                [env["RUSTC"], "lib.rs"], capture_output=True, text=True, check=True
            )
            assert result.stdout == f"{flag} lib.rs\n", result

        cases = [
            ({}, None),
            ({"RUSTFLAGS": " --sysroot=s  -Cx "}, f"--sysroot=s\x1f-Cx\x1f{flag}"),
            ({"RUSTFLAGS": ""}, flag),
            ({"CARGO_ENCODED_RUSTFLAGS": "a b", "RUSTFLAGS": "c"}, f"a b\x1f{flag}"),
        ]
        with mock.patch.object(helper.os, "name", "nt"):
            for flags, expected in cases:
                env = {"RUSTC": echo, **flags}
                remap_rust_paths(helper, env, tmp)
                assert env["RUSTC"] == echo, env
                assert env.get("CARGO_ENCODED_RUSTFLAGS") == expected, env


def main() -> None:
    """Run every build helper check."""
    helper = load_helper()
    check_msvc_env(helper)
    check_worktree_root(helper)
    check_clang_cl(helper)
    check_rustc_remap(helper)


def clang_cl_inputs() -> dict[str, str]:
    """Return the ambient environment a clang-cl build starts from."""
    return {
        "CC": "llvm/bin/clang-cl.exe",
        "PATH": "/usr/bin",
        "PYTHONPATH": "venv",
        "CFLAGS": "--target=x86_64-pc-windows-msvc /imsvcsdk/ucrt /MD -fPIC",
        "CXXFLAGS": "/clang:-isystem /clang:libcxx /std:c++17",
        "LDSHAREDFLAGS": "/clang:-Xlinker /clang:/LIBPATH:sdk/lib "
        "/clang:-Xlinker /clang:/DLL "
        "/clang:-fuse-ld=lld -resource-dir=" + str(Path("resource").absolute()),
    }


def check_clang_cl_site(site: dict[str, object], llvm_bin: Path) -> None:
    """Check that the generated sitecustomize redirects the MSVC tools to LLVM."""
    assert site["_TOOLS"] == {
        "cl.exe": str(llvm_bin / "clang-cl.exe"),
        "link.exe": str(llvm_bin / "lld-link.exe"),
        "lib.exe": str(llvm_bin / "llvm-lib.exe"),
    }, site["_TOOLS"]
    finder = cast("type", site["_ClangClFinder"])
    assert finder().find_spec("json", None) is None


def check_clang_cl_flags(env: dict[str, str]) -> None:
    """Check that CL and _LINK_ carry the rewritten clang-cl flags, without /DLL."""
    ucrt = Path("sdk/ucrt").absolute()
    libcxx = Path("libcxx").absolute()
    expected_cl = (
        "--target=x86_64-pc-windows-msvc "
        f'"/imsvc{ucrt}" /MD /clang:-isystem "/clang:{libcxx}"'
    )
    assert env["CL"] == expected_cl, env["CL"]
    sdk_lib = Path("sdk/lib").absolute()
    resource_lib = Path("resource/lib/windows").absolute()
    expected_link = f'"/LIBPATH:{sdk_lib}" /LIBPATH:{resource_lib}'
    assert env["_LINK_"] == expected_link, env["_LINK_"]


def check_cargo_linker(env: dict[str, str], llvm_bin: Path) -> None:
    """Check that cargo links with the toolchain's lld-link, not Visual Studio's link.exe."""
    for arch in ("X86_64", "AARCH64"):
        key = f"CARGO_TARGET_{arch}_PC_WINDOWS_MSVC_LINKER"
        assert env[key] == str(llvm_bin / "lld-link.exe"), env.get(key)


def check_clang_cl(helper: ModuleType) -> None:
    """Check that the helper recognizes clang-cl and rewrites the environment."""
    assert is_clang_cl(helper, "external/llvm/bin/clang-cl.exe")
    assert not is_clang_cl(helper, "external/llvm/bin/clang.exe")
    cwd = Path.cwd()
    with tempfile.TemporaryDirectory() as tmp:
        os.chdir(tmp)
        try:
            for directory in (
                "llvm/bin",
                "sdk/ucrt",
                "libcxx",
                "sdk/lib",
                "resource/lib/windows",
            ):
                Path(directory).mkdir(parents=True)
            env = clang_cl_inputs()
            clang_cl_env(helper, env, tmp)
            site_dir = Path(tmp) / ".clang_cl_site"
            assert env["PATH"] == "/usr/bin", env["PATH"]
            assert env["PYTHONPATH"] == str(site_dir) + os.pathsep + "venv", env[
                "PYTHONPATH"
            ]
            module = load_module("sitecustomize", site_dir / "sitecustomize.py")
            site = vars(module)
            sys.meta_path[:] = [
                finder
                for finder in sys.meta_path
                if not isinstance(finder, site["_ClangClFinder"])
            ]
            check_clang_cl_site(site, Path("llvm/bin").absolute())
            check_clang_cl_flags(env)
            check_cargo_linker(env, Path("llvm/bin").absolute())
        finally:
            os.chdir(cwd)


if __name__ == "__main__":
    main()
