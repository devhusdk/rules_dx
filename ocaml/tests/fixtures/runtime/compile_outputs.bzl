"""The files one OCaml compile or link writes, built with a chosen emitter."""

load("//ocaml:defs.bzl", "OCamlCmtInfo")

visibility("private")

_EMITTER = "//ocaml/private/toolchain:emitter"

def _emitter_impl(_settings, attr):
    return {_EMITTER: attr.emitter}

_emitter = transition(implementation = _emitter_impl, inputs = [], outputs = [_EMITTER])

def _impl(ctx):
    target = ctx.attr.target[0]
    owned = target[OCamlCmtInfo].owned if OCamlCmtInfo in target else []
    typed = [f for e in owned for f in (e.cmt, e.cmti) if f]
    groups = target[OutputGroupInfo] if OutputGroupInfo in target else None
    objects = groups.ofiles if hasattr(groups, "ofiles") else depset()
    return [
        DefaultInfo(files = depset(typed, transitive = [target[DefaultInfo].files])),
        OutputGroupInfo(ofiles = objects),
    ]

ocaml_compile_outputs = rule(
    implementation = _impl,
    doc = "Returns the outputs, typed trees and object files of one OCaml target built with the given emitter.",
    attrs = {
        "emitter": attr.string(mandatory = True, values = ["sys", "vm"], doc = "The emitter to build with."),
        "target": attr.label(mandatory = True, cfg = _emitter, doc = "The OCaml module, signature or binary."),
    },
)
