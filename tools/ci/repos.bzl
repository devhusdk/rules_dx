"""Snapshots of the sources of this module that tests read instead of the checkout."""

_MAX_DIRS = 1000000

_SKIPPED_NAMES = [".cache", ".direnv", ".git", ".opencode", ".ruff_cache", ".tmp", "__pycache__", "node_modules", "target"]

def ignored_paths(bazelignore):
    """Returns the root-relative paths a .bazelignore text lists, without trailing slashes."""
    paths = {}
    for line in bazelignore.splitlines():
        line = line.strip()
        if line and not line.startswith("#"):
            paths[line.rstrip("/")] = True
    return paths

def skipped(path, entry, ignored):
    """True when the walk leaves out the entry at the root-relative path."""

    if path in ignored or path == ".dx/local" or entry.name in _SKIPPED_NAMES or (path == entry.name and entry.name.startswith("bazel-")):
        return True
    return entry.is_dir and entry.is_link

def walk(ignored, readdir, roots = [""]):
    """Returns the directories listed and the files found under the roots, as sorted root-relative paths."""
    directories = []
    found = []
    pending = list(roots)
    for _ in range(_MAX_DIRS):
        if not pending:
            break
        directory = pending.pop()
        directories.append(directory)
        for entry in readdir(directory):
            path = directory + "/" + entry.name if directory else entry.name
            if skipped(path, entry, ignored):
                continue
            if entry.is_dir:
                pending.append(path)
            else:
                found.append(path)
    if pending:
        fail("more than {} directories under the root".format(_MAX_DIRS))
    return struct(directories = sorted(directories), files = sorted(found))

def _starlark(name):
    return name == "BUILD" or name == "BUILD.bazel" or name.endswith(".bzl")

def _data(path, name):
    if name == "MODULE.bazel" or name.endswith((".BUILD", ".BUILD.bazel")):
        return True
    if name == "lang.json":
        return path.count("/") == 1
    if name == "pins.json" or path in (".bazelrc", ".bazelignore"):
        return True
    if path.startswith(".github/workflows/") and name.endswith((".yml", ".yaml")):
        return True
    return path == "docs/cli/commands/README.md"

def consumer_fixture_paths(paths):
    """Returns the text files among the consumer fixture paths, grouped by language."""
    langs = {}
    for path in paths:
        if not path.endswith(".png"):
            langs.setdefault(path.partition("/")[0], []).append(path)
    return langs

def with_default_modules(lang, texts, template, version):
    """Returns the fixture texts of a language, with the default consumer.MODULE.bazel added when it has none."""
    path = lang + "/tests/consumer/consumer.MODULE.bazel"
    if path in texts:
        return texts
    return dict(texts, **{path: template.replace("{version}", version)})

def e2e_generated(path):
    """True when dx generate or Bazel writes the e2e path, so @dx_consumer_fixtures//:e2e.json leaves it out."""
    return path.rpartition("/")[2] in (".dx", "MODULE.bazel.lock") or path.endswith("/third_party/rules_dx")

def _without_e2e_generated(readdir):
    def filtered(path):
        return [entry for entry in readdir(path) if not e2e_generated(path + "/" + entry.name)]

    return filtered

def _entry(parent, entry):
    is_dir = entry.is_dir
    return struct(
        name = entry.basename,
        is_dir = is_dir,
        is_link = is_dir and str(entry.realpath) != parent + "/" + entry.basename,
    )

def _readdir(root):
    def readdir(path):
        directory = root.get_child(*path.split("/")) if path else root
        parent = str(directory.realpath)
        return [_entry(parent, entry) for entry in directory.readdir(watch = "yes")]

    return readdir

def _test_tags_sources_impl(rctx):
    """Writes all_paths.json, sources.json for BUILD and .bzl texts, and files.json for the other texts tests read."""
    root = rctx.path(Label("//:MODULE.bazel")).dirname
    ignored = ignored_paths(rctx.read(root.get_child(".bazelignore"), watch = "yes"))
    sources = {}
    files = {}
    paths = walk(ignored, _readdir(root)).files
    for path in paths:
        name = path.rpartition("/")[2]
        if _starlark(name):
            sources[path] = rctx.read(root.get_child(*path.split("/")), watch = "yes")
        elif _data(path, name):
            files[path] = rctx.read(root.get_child(*path.split("/")), watch = "yes")
    langs = {
        path.removesuffix("/lang.json"): True
        for path in files
        if path.count("/") == 1 and path.endswith("/lang.json")
    }
    for lang in langs:
        readme = root.get_child(lang, "README.md")
        if readme.exists:
            files[lang + "/README.md"] = rctx.read(readme, watch = "yes")
    rctx.file("sources.json", json.encode(sources))
    rctx.file("files.json", json.encode(files))
    rctx.file("all_paths.json", json.encode(paths))
    rctx.file("BUILD.bazel", 'exports_files(["sources.json", "files.json", "all_paths.json"])\n')
    return rctx.repo_metadata(reproducible = True)

test_tags_sources = repository_rule(
    implementation = _test_tags_sources_impl,
    doc = "Snapshots the BUILD, .bzl and config files of the root module that tests read.",
)

def _consumer_fixtures_impl(rctx):
    """Writes <lang>.json with the texts under <lang>/tests/consumer, consumer.json with all of them, and e2e.json with the e2e workspace."""
    root = rctx.path(Label("//:MODULE.bazel")).dirname
    readdir = _readdir(root)
    roots = []
    for entry in readdir(""):
        if skipped(entry.name, entry, {}) or not entry.is_dir:
            continue
        lang_json = root.get_child(entry.name, "lang.json")
        consumer = root.get_child(entry.name, "tests", "consumer")
        rctx.watch(lang_json)
        rctx.watch(consumer)
        if lang_json.exists and consumer.is_dir:
            roots.append(entry.name + "/tests/consumer")
    template = rctx.read(Label("//tools/testing/consumer:consumer_module.tmpl"), watch = "yes")

    version = rctx.read(root.get_child("MODULE.bazel"), watch = "yes").split(" version = \"", 1)[1].split("\"")[0]
    everything = {}
    exported = ["consumer.json"]
    for lang, paths in consumer_fixture_paths(walk({}, readdir, roots).files).items():
        texts = {path: rctx.read(root.get_child(*path.split("/")), watch = "yes") for path in paths}
        texts = with_default_modules(lang, texts, template, version)
        rctx.file(lang + ".json", json.encode(texts))
        everything.update(texts)
        exported.append(lang + ".json")
    rctx.file("consumer.json", json.encode(everything))
    e2e = walk({}, _without_e2e_generated(readdir), ["e2e"]).files
    rctx.file("e2e.json", json.encode({path.removeprefix("e2e/"): rctx.read(root.get_child(*path.split("/")), watch = "yes") for path in e2e}))
    exported.append("e2e.json")
    rctx.file("BUILD.bazel", "exports_files(%r)\n" % sorted(exported))
    return rctx.repo_metadata(reproducible = True)

consumer_fixtures = repository_rule(
    implementation = _consumer_fixtures_impl,
    doc = "Snapshots the text files under the tests/consumer directory of each language and under e2e.",
)

_API_INTERNAL_MACROS = ["real_source_target"]

_API_SCOPE = """
filegroup(
    name = "dx_api_forwards_scope",
    srcs = [":" + n for n, r in existing_rules().items() if r["generator_function"] and r["generator_function"] not in %r],
)
""" % _API_INTERNAL_MACROS

def api_skipped(name):
    """Whether api_fixtures leaves the consumer fixture file name out of @dx_api_fixtures."""
    return name == "consumer.MODULE.bazel"

def _api_fixtures_impl(rctx):
    root = rctx.path(Label("//:MODULE.bazel")).dirname
    pending = []
    for lang in root.readdir(watch = "yes"):
        if not lang.is_dir or lang.basename.startswith((".", "bazel-")):
            continue
        consumer = lang.get_child("tests", "consumer")
        rctx.watch(consumer)
        if consumer.is_dir:
            pending.append((lang.basename + "/tests/consumer", consumer))
    for _ in range(_MAX_DIRS):
        if not pending:
            break
        path, directory = pending.pop()
        for entry in directory.readdir(watch = "yes"):
            child = path + "/" + entry.basename
            if entry.is_dir:
                pending.append((child, entry))
            elif not api_skipped(entry.basename):
                text = rctx.read(entry, watch = "yes")
                if entry.basename == "BUILD.bazel":
                    text += _API_SCOPE
                rctx.file(child, text)
    if pending:
        fail("the consumer fixtures hold more than %d directories" % _MAX_DIRS)
    rctx.file("BUILD.bazel", "")
    return rctx.repo_metadata(reproducible = True)

api_fixtures = repository_rule(
    implementation = _api_fixtures_impl,
    doc = "Copies each <lang>/tests/consumer directory with a dx_api_forwards_scope filegroup in each BUILD.bazel.",
)
