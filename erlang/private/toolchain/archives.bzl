"""The repository rule that acquires one relocatable Erlang/OTP tree."""

load("//core:deb_closure.bzl", "deb_closure")
load("//core:fetch.bzl", "fetch_pin")

visibility(["//erlang/tests"])

CLOSURE_DIR = "dx_closure"

VERSION_FILE = "DX_OTP_VERSION"

DROPPED_PATHS = ["Install", "misc"]

WINDOWS_DROPPED_PATHS = ["doc", "vc_redist.exe"]

DROPPED_APPLICATIONS = ["wx"]

DROPPED_APPLICATION_DIRS = ["doc", "examples", "src"]

BIN_TOOLS = ["ct_run", "dialyzer", "erl_call", "erlc", "escript", "typer"]

BOOT_FILES = ["no_dot_erlang.boot", "start_clean.boot", "start_sasl.boot"]

_OTP_BUILD = """load("@rules_cc//cc:defs.bzl", "cc_library")
load("@rules_dx//erlang/private/toolchain:otp.bzl", "dx_otp", "erlang_toolchain")

package(default_visibility = ["//visibility:public"])

dx_otp(
    name = "otp",
    srcs = glob(["**"], exclude = ["BUILD.bazel", "REPO.bazel"]),
    root = "{version_file}",
    version = "{version}",
)

erlang_toolchain(
    name = "toolchain",
    otp = ":otp",
)

cc_library(
    name = "erl_nif",
    hdrs = glob(["{include}/*.h"], allow_empty = False),
    features = ["external_include_paths"],
    includes = ["{include}"],
)
"""

def decode_otp(pin):
    """Returns the cell otp_pin encoded."""
    fields = json.decode(pin)
    fields["runtime"] = [struct(**package) for package in fields["runtime"]]
    return struct(**fields)

def nif_include_dir(erts_version):
    """Returns the OTP-relative directory that holds erl_nif.h."""
    return "erts-" + erts_version + "/include"

def erts_mismatch_message(expected, found_dirs, otp_version):
    """Returns the error for an OTP archive whose erts directory differs from the ERTS_VERSION pin."""
    found = ", ".join(sorted(found_dirs)) if found_dirs else "none"
    return (
        "OTP archive ships no erts-" + expected + " directory (found: " + found + "); " +
        "set ERTS_VERSION in erlang/private/toolchain/pins.bzl to match the erts-* directory of OTP " + otp_version
    )

RESTORE_VARIABLE = "DX_ERL_LOADER_RESTORE"

RESTORE_EVAL = 'case os:getenv("' + RESTORE_VARIABLE + '") of false -> ok; "" -> os:unsetenv("LD_LIBRARY_PATH"); Saved -> os:putenv("LD_LIBRARY_PATH", Saved) end.'

def erl_script(source, closure):
    """Returns the relocatable erl launcher whose loader path covers only the emulator."""
    marker = "export PROGNAME\n"
    launch = 'exec "$BINDIR/erlexec" ${1+"$@"}'
    if marker not in source:
        fail("erl.src no longer exports PROGNAME")
    if launch not in source:
        fail("erl.src no longer execs erlexec")
    relocated = source.replace("%FINAL_ROOTDIR%", "/nonexistent")
    if not closure:
        return relocated
    loader = RESTORE_VARIABLE + '="${LD_LIBRARY_PATH-}"\nexport ' + RESTORE_VARIABLE + "\n"
    loader += 'LD_LIBRARY_PATH="$ROOTDIR/' + closure + '/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"\nexport LD_LIBRARY_PATH\n'
    restored = 'exec "$BINDIR/erlexec" -eval \'' + RESTORE_EVAL + '\' ${1+"$@"}'
    return relocated.replace(marker, marker + loader).replace(launch, restored)

def dropped_application(directory):
    """Returns whether one lib directory is an application the runtime drops."""
    return directory.split("-")[0] in DROPPED_APPLICATIONS

def _link(rctx, target, link):
    rctx.delete(link)
    rctx.symlink(target, link)

def _install(rctx, closure):
    erts_bin = "erts-" + rctx.attr.erts_version + "/bin/"
    erl = erl_script(rctx.read(erts_bin + "erl.src"), closure)
    rctx.file(erts_bin + "erl", erl, executable = True)
    rctx.file("bin/erl", erl, executable = True)
    for tool in BIN_TOOLS:
        _link(rctx, erts_bin + tool, "bin/" + tool)
    release = "releases/" + rctx.attr.otp_release + "/"
    for boot in BOOT_FILES:
        _link(rctx, release + boot, "bin/" + boot)
    _link(rctx, release + "start_clean.boot", "bin/start.boot")
    _link(rctx, release + "start_clean.script", "bin/start.script")
    rctx.file("releases/start_erl.data", rctx.attr.erts_version + " " + rctx.attr.otp_release + "\n")
    rctx.file("releases/RELEASES", rctx.read("releases/RELEASES.src").replace("%ERL_ROOT%/", ""))

def is_windows_cell(cell):
    """Returns whether a pinned cell runs on Windows."""
    return "@platforms//os:windows" in cell.exec_compatible_with

def _prune(rctx, windows):
    for path in DROPPED_PATHS + (WINDOWS_DROPPED_PATHS if windows else []):
        rctx.delete(path)
    for app in rctx.path("lib").readdir():
        if dropped_application(app.basename):
            rctx.delete(app)
            continue
        for sub in DROPPED_APPLICATION_DIRS:
            rctx.delete(app.get_child(sub))

_BEAMS_BUILD = """filegroup(
    name = "beams",
    srcs = glob(["lib/*/ebin/*.beam"], exclude = {dropped}),
    visibility = ["//visibility:public"],
)
"""

def _otp_beams_repo_impl(rctx):
    cell = decode_otp(rctx.attr.pin)
    fetch_pin(rctx, cell, strip_prefix = cell.strip_prefix)
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", _BEAMS_BUILD.format(
        dropped = repr(["lib/" + app + "-*/**" for app in DROPPED_APPLICATIONS]),
    ))
    return rctx.repo_metadata(reproducible = True)

otp_beams_repo = repository_rule(
    implementation = _otp_beams_repo_impl,
    doc = "Unpacks the compiled modules of one OTP tree without installing it.",
    attrs = {
        "pin": attr.string(mandatory = True, doc = "JSON of the cell, from otp_pin."),
    },
)

def _otp_repo_impl(rctx):
    cell = decode_otp(rctx.attr.pin)
    erts_version = rctx.attr.erts_version
    otp_version = rctx.attr.otp_version
    include = nif_include_dir(erts_version)
    fetch_pin(rctx, cell, strip_prefix = cell.strip_prefix)
    if rctx.read("releases/" + rctx.attr.otp_release + "/OTP_VERSION").strip() != otp_version:
        fail("OTP archive is not release " + otp_version)
    windows = is_windows_cell(cell)
    _prune(rctx, windows)
    if not rctx.path(include + "/erl_nif.h").exists:
        found = [p.basename for p in rctx.path(".").readdir() if p.basename.startswith("erts-")]
        if "erts-" + erts_version not in found:
            fail(erts_mismatch_message(erts_version, found, otp_version))
        fail("OTP archive ships no " + include + "/erl_nif.h")
    if windows:
        if not rctx.path("bin/erl.exe").exists:
            fail("OTP archive ships no bin/erl.exe")
    else:
        _install(rctx, CLOSURE_DIR if cell.runtime else None)
    if cell.runtime:
        deb_closure(rctx, lambda package: package.urls, cell.runtime, CLOSURE_DIR)
    rctx.file(VERSION_FILE, otp_version + "\n")
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", _OTP_BUILD.format(
        closure = CLOSURE_DIR,
        version = otp_version,
        version_file = VERSION_FILE,
        include = include,
    ))
    return rctx.repo_metadata(reproducible = True)

otp_repo = repository_rule(
    implementation = _otp_repo_impl,
    doc = "Acquires one relocatable OTP tree plus its native runtime closure.",
    attrs = {
        "erts_version": attr.string(mandatory = True, doc = "ERTS version of the release."),
        "otp_release": attr.string(mandatory = True, doc = "Major OTP release."),
        "otp_version": attr.string(mandatory = True, doc = "Full OTP version."),
        "pin": attr.string(mandatory = True, doc = "JSON of the host cell, from otp_pin."),
    },
)
