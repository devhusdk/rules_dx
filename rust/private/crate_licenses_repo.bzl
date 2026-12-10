"""Writes the CARGO_PKG_LICENSE of every registry crate in rules_rs hub Cargo.lock files."""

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

def env_license(text):
    """Returns the CARGO_PKG_LICENSE value of a cargo env file, or None when blank."""
    for line in text.splitlines():
        if line.startswith("CARGO_PKG_LICENSE="):
            return line[len("CARGO_PKG_LICENSE="):].strip() or None
    return None

def crate_env_label(hub_repo, name, version):
    """Returns the cargo env file label in the rules_rs crate repo of one hub crate."""
    return Label("@@%s__%s-%s//:cargo_toml_env_vars.env" % (hub_repo, name, version.replace("+", "-")))

def _crate_licenses_repo_impl(rctx):
    """Reads each hub crate's cargo env file and writes licenses.json."""
    licenses = {}
    for lock, hub in rctx.attr.locks.items():
        hub_repo = Label("@%s//:BUILD.bazel" % hub).repo_name
        for name, version in lock_crates(rctx.read(lock)):
            env = rctx.read(crate_env_label(hub_repo, name, version))
            licenses[(name, version)] = env_license(env)
    rctx.file("licenses.json", json.encode_indent([
        {"license": licenses[key], "name": key[0], "version": key[1]}
        for key in sorted(licenses.keys())
    ]) + "\n")
    rctx.file("BUILD.bazel", "exports_files([\"licenses.json\"])\n")
    return rctx.repo_metadata(reproducible = True)

crate_licenses_repo = repository_rule(
    implementation = _crate_licenses_repo_impl,
    doc = "Writes licenses.json with the license of every registry crate of each hub.",
    attrs = {
        "locks": attr.label_keyed_string_dict(allow_files = True, doc = "Cargo.lock to hub name."),
    },
)
