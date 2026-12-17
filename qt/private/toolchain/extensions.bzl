"""The qt module extension."""

load("//cli/prebuilt:launcher.bzl", "FROM_SOURCE", "native_launcher_repos")
load(":archives.bzl", "cell_repository_name", "effective_cells", "is_base_module", "qt_cell_repo")
load(":hub_repo.bzl", "qt_hub")
load(":pins.bzl", "MODULES", "QT_VERSION")
load(":repos.bzl", "HUB_NAME", "LICENSE_TEXTS", "cell_constraints", "cell_spec", "consumer_cells", "default_request", "hub_build", "module_repository_name", "no_match_error", "pin_errors", "qualified_cells", "request_errors")

_HOST_BUILD = """load("@bazel_skylib//rules:common_settings.bzl", "string_setting")
load("@platforms//host:constraints.bzl", "HOST_CONSTRAINTS")
load("{platform_bzl}", "qt_host_cell")

string_setting(
    name = "cell",
    build_setting_default = qt_host_cell(HOST_CONSTRAINTS),
    visibility = ["//visibility:public"],
)
"""

def _merge(requests):
    """Returns the one request the configure tags of every module add up to."""
    request = default_request()
    fields = {"mirror": "", "runtime_mirror": "", "version": request.version}
    for tag in requests:
        for field in fields:
            value = getattr(tag, field)
            if value == "" or value == getattr(request, field):
                continue
            if fields[field] not in ["", getattr(request, field), value]:
                fail("qt: configure tags set " + field + " to both '" + fields[field] + "' and '" + value + "'")
            fields[field] = value
    return struct(
        mirror = fields["mirror"],
        runtime_mirror = fields["runtime_mirror"],
        version = fields["version"],
    )

def _msvc_runtime(module_ctx):
    """Returns the one MSVC runtime the msvc_runtime tags of every module name, or None."""
    found = None
    for module in module_ctx.modules:
        for tag in module.tags.msvc_runtime:
            pair = struct(notice = tag.notice, runtime = tag.runtime)
            if found != None and found != pair:
                fail("qt: msvc_runtime tags name both " + str(found.runtime) + " and " + str(pair.runtime))
            found = pair
    return found

def _qt_impl(module_ctx):
    requests = []
    tags = []
    msvc = _msvc_runtime(module_ctx)
    for module in module_ctx.modules:
        for tag in module.tags.cell:
            if not module.is_root:
                fail("qt: cell '" + tag.name + "' comes from module '" + module.name + "'; only the root module may declare cells")
            if not tag.spec.name.endswith(".json"):
                fail("qt: cell '" + tag.name + "' spec '" + str(tag.spec) + "' is not a .json file")
            tags.append(struct(
                constraints = [str(label) for label in tag.constraints],
                layout = tag.layout,
                name = tag.name,
                spec = module_ctx.read(module_ctx.path(tag.spec)),
            ))
        if len(module.tags.configure) > 0 and not module.is_root:
            fail("qt: configure comes from module '" + module.name + "'; only the root module may call configure")
        if len(module.tags.configure) > 1:
            fail("qt: call qt.configure() at most once")
        for tag in module.tags.configure:
            requests.append(struct(
                mirror = tag.mirror,
                runtime_mirror = tag.runtime_mirror,
                version = tag.version,
            ))
    request = _merge(requests)
    failures = request_errors(request)
    if len(failures) > 0:
        fail("; ".join(failures))
    consumer, errors = consumer_cells(tags)
    table = effective_cells(consumer)
    errors = errors + pin_errors(table)
    if len(errors) > 0:
        fail("qt: " + "; ".join(errors))
    layouts = {tag.name: tag.layout for tag in tags}
    constraints = cell_constraints(tags)
    cells = {}
    for cell in qualified_cells(table):
        cells[cell] = cell_repository_name(cell)
        entry = ""
        if cell in consumer:
            entry = json.encode({
                "layout": layouts[cell],
                "spec": cell_spec(consumer[cell]),
            })
        windows = {}
        if table[cell].layout.os == "windows" and msvc != None:
            windows = {"msvc_notice": msvc.notice, "msvc_runtime": msvc.runtime}
        for module in sorted(MODULES.keys()):
            qt_cell_repo(
                name = module_repository_name(cell, module),
                cell = cell,
                entry = entry,
                license_texts = json.encode(LICENSE_TEXTS) if is_base_module(module) else "{}",
                mirror = request.mirror,
                module = module,
                prefix = cells[cell],
                requires = ["@" + module_repository_name(cell, required) + "//:BUILD.bazel" for required in MODULES[module].requires],
                runtime_mirror = request.runtime_mirror,
                **windows
            )
    qt_hub(
        name = HUB_NAME,
        files = {"BUILD.bazel": hub_build(
            cells,
            str(Label("//qt/private:defs.bzl")),
            {cell: constraints[cell] for cell in cells},
            no_match_error(table),
        )},
    )
    qt_hub(
        name = "qt_host",
        files = {"BUILD.bazel": _HOST_BUILD.format(platform_bzl = str(Label("//qt/private:platform.bzl")))},
    )
    native_launcher_repos(name = "qt_launcher", modules = module_ctx.modules, ext = "qt")
    return module_ctx.extension_metadata(reproducible = True)

qt = module_extension(
    implementation = _qt_impl,
    doc = "Acquires the pinned Qt SDK, its runtime closure, the native launcher and the Qt cell of the host on first use.",
    tag_classes = {
        "from_source": FROM_SOURCE,
        "configure": tag_class(
            doc = "Requests optional mirrors.",
            attrs = {
                "mirror": attr.string(default = "", doc = "Https mirror of the Qt online repository."),
                "runtime_mirror": attr.string(default = "", doc = "Https mirror of vault.almalinux.org."),
                "version": attr.string(default = QT_VERSION, doc = "Qt version; only the pinned one is accepted."),
            },
        ),
        "msvc_runtime": tag_class(
            doc = "Names the MSVC redistributable that Windows cells ship next to Qt.",
            attrs = {
                "notice": attr.label(mandatory = True, allow_single_file = True, doc = "Notice text shipped with the redistributable."),
                "runtime": attr.label(mandatory = True, allow_single_file = True, doc = "BUILD.bazel file of the repository that holds the redistributable sysroot."),
            },
        ),
        "cell": tag_class(
            doc = "Declares a Qt cell from a JSON spec; a pinned cell of the same name is replaced.",
            attrs = {
                "constraints": attr.label_list(doc = "Platform constraints the cell serves."),
                "layout": attr.string(default = "linux", doc = "File layout of the cell's Qt archives."),
                "name": attr.string(mandatory = True, doc = "Cell name; each Qt module of the cell is acquired into @dx_qt_<name>_<module>."),
                "spec": attr.label(mandatory = True, doc = "JSON file with the cell's archives, directory, release and runtime closure."),
            },
        ),
    },
)
