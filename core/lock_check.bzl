"""Validates that a dependency set's lock records the set's current manifests."""

load("//core:resources.bzl", "dx_check_resources")
load("//core/modules:lock_registry.bzl", "LOCK_REGISTRY")

visibility("public")

def _dx_lock_check_impl(ctx):
    stamp = ctx.actions.declare_file(ctx.label.name + ".ok")
    args = ctx.actions.args()
    args.add("--set=" + ctx.attr.set)
    args.add("--ecosystem=" + ctx.attr.ecosystem)
    args.add(stamp, format = "--stamp=%s")
    inputs = list(ctx.files.inputs)
    if ctx.file.lock:
        args.add(ctx.file.lock, format = "--lock=%s")
        inputs.append(ctx.file.lock)
    args.add_all(ctx.files.inputs)
    ctx.actions.run(
        executable = ctx.executable._lock_check,
        arguments = ["lock_check", args],
        inputs = inputs,
        outputs = [stamp],
        mnemonic = "DxLockCheck",
        resource_set = dx_check_resources,
        progress_message = "Dx check lock of " + ctx.attr.set,
    )
    return [
        DefaultInfo(files = depset()),
        OutputGroupInfo(_validation = depset([stamp])),
    ]

_dx_lock_check = rule(
    implementation = _dx_lock_check_impl,
    doc = "Fails the build when the lock of one dependency set is stale or missing.",
    attrs = {
        "ecosystem": attr.string(doc = "Lock registry ecosystem of the set.", mandatory = True),
        "inputs": attr.label_list(doc = "Manifest, state, source and toolchain files the lock records.", allow_files = True),
        "lock": attr.label(doc = "The lock; absent when the set has none yet.", allow_single_file = True),
        "set": attr.string(doc = "Dependency set name the stale message names.", mandatory = True),
        "_lock_check": attr.label(
            cfg = "exec",
            default = "@dx_prebuilt//dx:lock_check",
            executable = True,
        ),
    },
)

def dx_lock_check(name, set, ecosystem, dir = "", **kwargs):
    """Checks the lock of dependency set `set` in `dir`, relative to this package."""
    entry = LOCK_REGISTRY.get(ecosystem)
    if not entry or not entry["lock"]:
        fail("dx_lock_check {}: ecosystem {} has no lock".format(name, ecosystem))
    prefix = dir + "/" if dir else ""
    patterns = [entry["manifest"]] + entry["sources"] + ([entry["state"]] if entry["state"] else [])
    locks = native.glob([prefix + entry["lock"]], allow_empty = True)
    _dx_lock_check(
        name = name,
        set = set,
        ecosystem = ecosystem,
        inputs = native.glob([prefix + pattern for pattern in patterns], allow_empty = True) + [Label(label) for label in entry["toolchain_inputs"]],
        lock = locks[0] if locks else None,
        **kwargs
    )
