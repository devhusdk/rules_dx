"""Runs the pinned patchelf of a repository host."""

load("//core:ghcr.bzl", "fetch_cell")
load("//core:host.bzl", "host_cell")

visibility(["//java/private/grpc", "//swift/private/toolchain"])

_DIR = "_patchelf"

def with_patchelf(rctx, pins, commands):
    """Downloads the patchelf of the host from pins by host cell, runs it with each argument list of commands and deletes it."""
    host = host_cell(rctx)
    if host not in pins:
        fail("{}: patchelf is pinned for {} hosts only, not {}".format(rctx.name, ", ".join(sorted(pins)), host))
    fetch_cell(rctx, pins[host], output = _DIR)
    patchelf = rctx.path(_DIR + "/" + pins[host]["binary"])
    for command in commands:
        result = rctx.execute([patchelf] + command)
        if result.return_code != 0:
            fail("{}: patchelf {} failed ({}):\n{}{}".format(rctx.name, " ".join([str(arg) for arg in command]), result.return_code, result.stdout, result.stderr))
    rctx.delete(_DIR)
