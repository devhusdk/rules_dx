"""The ansible hub: one repository whose collections are the locked Galaxy archives."""

load("//core:pins.bzl", "lock_problems", "lock_tag")
load(":collections_repo.bzl", "collections_repo")

visibility(["//ansible"])

def _fail(message):
    fail("ansible collections: " + message)

def _ansible_impl(mctx):
    direct = []
    dev = []
    seen = {}
    for module in mctx.modules:
        for tag in module.tags.lock:
            if tag.name in seen:
                _fail("hub %r is declared by both %s and %s" % (tag.name, seen[tag.name], module.name))
            seen[tag.name] = module.name
            text = mctx.read(tag.lock)
            problems = lock_problems(json.decode(text))
            if problems:
                _fail("%s %s" % (tag.lock, "; ".join(problems)))
            collections_repo(name = tag.name, lock = text)
            if module.is_root:
                if mctx.is_dev_dependency(tag):
                    dev.append(tag.name)
                else:
                    direct.append(tag.name)
    return mctx.extension_metadata(
        reproducible = True,
        root_module_direct_deps = direct,
        root_module_direct_dev_deps = dev,
    )

ansible = module_extension(
    doc = "Builds one hub of Galaxy collections per lock tag; check time never reaches Galaxy.",
    implementation = _ansible_impl,
    tag_classes = {"lock": lock_tag},
)
