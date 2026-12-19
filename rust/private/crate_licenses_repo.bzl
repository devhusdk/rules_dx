"""Lists the cargo env file of every registry crate in rules_rs hub Cargo.lock files."""

CRATE_ENV = "cargo_toml_env_vars.env"

def lock_crates(text):
    """Returns (name, version) of every [[package]] with a source."""
    found = []
    entry = None
    for line in text.splitlines():
        line = line.strip()
        if line.startswith("["):
            if entry and entry.get("source"):
                found.append((entry["name"], entry["version"]))
            entry = {} if line == "[[package]]" else None
            continue
        if entry == None or " = \"" not in line:
            continue
        key, value = line.split(" = ", 1)
        if key in ("name", "version", "source"):
            entry[key] = value.strip("\"")
    if entry and entry.get("source"):
        found.append((entry["name"], entry["version"]))
    return found

def crate_env_label(hub_repo, alias_build):
    """Returns the cargo env file label in the rules_rs crate repo that a hub crate alias package points to."""
    crate_repo = alias_build.split("actual = \"@", 1)[1].split("//", 1)[0]
    return Label("@@%s+%s//:%s" % (hub_repo.rpartition("+")[0], crate_repo, CRATE_ENV))

def _crate_licenses_repo_impl(rctx):
    """Writes crates.json and an envs filegroup without fetching any crate repo."""
    envs = {}
    for lock, hub in rctx.attr.locks.items():
        hub_repo = Label("@%s//:BUILD.bazel" % hub).repo_name
        for name, version in lock_crates(rctx.read(lock)):
            alias_build = rctx.read(Label("@%s//%s-%s:BUILD.bazel" % (hub, name, version)))
            envs[(name, version)] = crate_env_label(hub_repo, alias_build)
    keys = sorted(envs.keys())
    rctx.file("crates.json", json.encode_indent([
        {"env": "%s/%s" % (envs[key].repo_name, envs[key].name), "name": key[0], "version": key[1]}
        for key in keys
    ]) + "\n")
    rctx.file("BUILD.bazel", "\n".join([
        "exports_files([\"crates.json\"])",
        "",
        "filegroup(",
        "    name = \"envs\",",
        "    srcs = [",
    ] + ["        \"%s\"," % envs[key] for key in keys] + [
        "    ],",
        "    visibility = [\"//visibility:public\"],",
        ")",
        "",
    ]))
    return rctx.repo_metadata(reproducible = True)

crate_licenses_repo = repository_rule(
    implementation = _crate_licenses_repo_impl,
    doc = "Writes crates.json and an envs filegroup with the cargo env file of each hub crate.",
    attrs = {
        "locks": attr.label_keyed_string_dict(allow_files = True, doc = "Cargo.lock to hub name."),
    },
)
