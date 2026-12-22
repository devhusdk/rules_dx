"""Qt pin validation, request checks and the hub BUILD file."""

load("//cc/private/toolchain:pins.bzl", "GCC_RUNTIME_COPYING3")
load("//core:cells.bzl", "unsupported")
load("//core:hub.bzl", "UNSUPPORTED_TARGET", "render_config_settings", "render_unsupported_target")
load("//core:platform_table.bzl", "platform_constraints")
load("//core/modules:platform_keys.bzl", "HOST_PLATFORMS")
load(":archives.bzl", "archive_keys", "canonical_id_for", "cell_from_json", "cell_repository_name", "hub_targets", "target_module")
load(":modules.bzl", "LAYOUTS", "MODULES")
load(
    ":pins.bzl",
    "CELLS",
    "CLOSURES",
    "QT_LICENSE_TEXTS",
    "RUNTIME_REPOSITORIES",
)
load(":sdk.bzl", "QT_MIRROR", "QT_VERSION", "RUNTIME_MIRROR")

visibility(["//deploy/private", "//qt", "//qt/private", "//qt/private/platforms", "//qt/tests"])

HUB_NAME = "dx_qt"

LICENSE_TEXTS = {
    key: struct(sha256 = text.sha256, url = text.url, canonical_id = canonical_id_for(text.url))
    for key, text in QT_LICENSE_TEXTS.items()
} | {
    "qt/GPL-3.0-only.txt": struct(sha256 = GCC_RUNTIME_COPYING3["sha256"], url = GCC_RUNTIME_COPYING3["url"], canonical_id = GCC_RUNTIME_COPYING3["url"]),
}

QUALITY_TOOLS = ["qmlformat", "qmllint"]

_MSVC_ABI = "@llvm//constraints/windows/abi:msvc"

PINNED_CONSTRAINTS = {
    cell: platform_constraints(cell) + ([_MSVC_ABI] if CELLS[cell].layout.compiler == "msvc" else [])
    for cell in CELLS
}

_HEX = "0123456789abcdef"

_TOKEN = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789._-"

_NAME = "abcdefghijklmnopqrstuvwxyz0123456789_"

def module_repository_name(cell, module):
    """Returns the repository name one Qt module of one qualified cell is acquired into."""
    return cell_repository_name(cell) + "_" + module

def effective_cells(consumer):
    """Returns the pinned cells overlaid by the consumer cells of the same name."""
    return CELLS | consumer

def qualified_cells(cells = CELLS):
    """Returns the cells with pinned archives and probe evidence."""
    return [cell for cell in sorted(cells.keys()) if cells[cell].blocker == ""]

def _is_sha256(value):
    if len(value) != 64:
        return False
    for index in range(len(value)):
        if value[index] not in _HEX:
            return False
    return True

def _is_token(value, extra = ""):
    if value == "":
        return False
    for index in range(len(value)):
        if value[index] not in _TOKEN + extra:
            return False
    return True

def _is_file_name(value):
    if value in ["", ".", ".."]:
        return False
    for bad in ["/", "\\", "?", "#"]:
        if bad in value:
            return False
    return True

def _is_relative(value, banned = ""):
    if value == "" or value.startswith("/") or "\\" in value:
        return False
    for bad in banned.elems():
        if bad in value:
            return False
    for segment in value.split("/"):
        if segment in ["", ".", ".."]:
            return False
    return True

def _archive_errors(cell, key, archive, release):
    errors = []
    if not _is_file_name(archive.archive):
        errors.append("cell '" + cell + "' archive '" + key + "' file '" + archive.archive + "' is not a plain file name")
    if not archive.archive.startswith(release):
        errors.append("cell '" + cell + "' archive '" + key + "' is not from release " + release)
    if not archive.archive.endswith(".7z"):
        errors.append("cell '" + cell + "' archive '" + key + "' is not a .7z archive")
    if not _is_sha256(archive.sha256):
        errors.append("cell '" + cell + "' archive '" + key + "' sha256 is not 64 hex characters")
    return errors

def cell_errors(cell, entry):
    """Returns one error string per pin of one cell entry that is not ready to acquire."""
    errors = []
    if entry.blocker != "":
        if len(entry.archives) == 0:
            if entry.directory != "" or entry.release != "" or entry.runtime != None:
                errors.append("cell '" + cell + "' is blocked but names a release")
            return errors
    if entry.directory == "":
        errors.append("cell '" + cell + "' names no repository directory")
    elif not _is_relative(entry.directory, "?#:"):
        errors.append("cell '" + cell + "' directory '" + entry.directory + "' is not a relative url path")
    if not entry.release.startswith(QT_VERSION + "-"):
        errors.append("cell '" + cell + "' release '" + entry.release + "' is not a " + QT_VERSION + " release")
    if entry.layout == None:
        errors.append("cell '" + cell + "' names no layout")
        return errors
    if entry.runtime == None and entry.layout.os == "linux":
        errors.append("cell '" + cell + "' pins no runtime closure")
    for key in archive_keys(entry) + sorted(MODULES.keys()):
        if key not in entry.archives:
            errors.append("cell '" + cell + "' pins no '" + key + "' archive")
            continue
        errors.extend(_archive_errors(cell, key, entry.archives[key], entry.release))
    return errors

def _rpm_errors(package, arch):
    errors = []
    if not _is_token(package.name, "+"):
        errors.append("runtime package '" + package.name + "' name is not a plain package name")
    if not _is_file_name(package.file):
        errors.append("runtime package '" + package.name + "' file '" + package.file + "' is not a plain file name")
    if not package.file.startswith(package.name + "-") or not package.file.endswith("." + arch + ".rpm"):
        errors.append("runtime package '" + package.name + "' file '" + package.file + "' is not its " + arch + " rpm")
    if not _is_sha256(package.sha256):
        errors.append("runtime package '" + package.name + "' sha256 is not 64 hex characters")
    if package.repository not in RUNTIME_REPOSITORIES:
        errors.append("runtime package '" + package.name + "' repository '" + package.repository + "' is not one of " + ", ".join(RUNTIME_REPOSITORIES))
    if package.license == "":
        errors.append("runtime package '" + package.name + "' names no license")
    return errors

def _package_errors(runtime, package, names):
    errors = _rpm_errors(package, runtime.arch)
    if len(package.libraries) == 0:
        errors.append("runtime package '" + package.name + "' carries no libraries")
    if package.closure not in CLOSURES:
        errors.append("runtime package '" + package.name + "' closure '" + package.closure + "' is not one of " + ", ".join(CLOSURES))
    if package.license_from == "":
        texts = [key for key in runtime.license_texts.keys() if key.startswith(package.name + "/")]
        if package.license_dir != "" or len(texts) == 0:
            errors.append("runtime package '" + package.name + "' has no license text")
    elif package.license_from == package.name and package.license_dir == "":
        errors.append("runtime package '" + package.name + "' names no license directory")
    elif package.license_from not in names:
        errors.append("runtime package '" + package.name + "' takes its license from an unknown package")
    return errors

def runtime_errors(cell, runtime):
    """Returns one error string per pin of one runtime closure that is not ready to acquire."""
    errors = []
    for field, value in [("release", runtime.release), ("arch", runtime.arch)]:
        if not _is_token(value):
            errors.append("cell '" + cell + "' runtime " + field + " '" + value + "' is not made of letters, digits, '.', '_' and '-'")
    names = [package.name for package in runtime.packages]
    if names != sorted(names):
        errors.append("cell '" + cell + "' runtime packages are not sorted by name")
    for package in runtime.packages:
        errors.extend(_package_errors(runtime, package, names))
    errors.extend(_rpm_errors(runtime.font, "noarch"))
    if len(runtime.font.fonts) == 0 or runtime.font.license_dir == "":
        errors.append("font package '" + runtime.font.name + "' carries no fonts or license directory")
    for package in runtime.packages + [runtime.font]:
        paths = getattr(package, "libraries", []) + getattr(package, "display_libraries", []) + getattr(package, "fonts", [])
        if package.license_dir != "":
            paths = paths + [package.license_dir]
        for path in paths:
            if not _is_relative(path):
                errors.append("runtime package '" + package.name + "' path '" + path + "' is not a relative path")
    for key in sorted(runtime.license_texts.keys()):
        if not _is_relative(key):
            errors.append("cell '" + cell + "' license text '" + key + "' is not a relative path")
    return errors

def license_text_errors(texts):
    """Returns one error string per license text that is not pinned by an https url and sha256."""
    errors = []
    for key in sorted(texts.keys()):
        text = texts[key]
        if not text.url.startswith("https://"):
            errors.append("license text '" + key + "' does not use https")
        if not _is_sha256(text.sha256):
            errors.append("license text '" + key + "' sha256 is not 64 hex characters")
    return errors

def pin_errors(cells = CELLS):
    """Returns one error string per pin that is not ready to acquire."""
    errors = []
    if len(qualified_cells(cells)) == 0:
        errors.append("no cell is qualified")
    for cell in sorted(cells.keys()):
        errors.extend(cell_errors(cell, cells[cell]))
    for name in sorted(MODULES.keys()):
        for required in MODULES[name].requires:
            if required not in MODULES:
                errors.append("module '" + name + "' requires unknown module '" + required + "'")
    texts = {}
    for cell in qualified_cells(cells):
        runtime = cells[cell].runtime
        if runtime == None:
            continue
        errors.extend(runtime_errors(cell, runtime))
        for key in runtime.license_texts:
            texts[cell + ": " + key] = runtime.license_texts[key]
    errors.extend(license_text_errors(texts))
    errors.extend(license_text_errors(LICENSE_TEXTS))
    return errors

def default_request():
    """Returns the request a bare or absent qt.configure() makes."""
    return struct(
        mirror = QT_MIRROR,
        runtime_mirror = RUNTIME_MIRROR,
        version = QT_VERSION,
    )

def request_errors(request):
    """Returns one error string per rejected field of one acquisition request."""
    errors = []
    if request.version != QT_VERSION:
        errors.append("qt: version '" + request.version + "' is not pinned; want " + QT_VERSION)
    for field, value in [("mirror", request.mirror), ("runtime_mirror", request.runtime_mirror)]:
        if not value.startswith("https://"):
            errors.append("qt: " + field + " '" + value + "' must use https")
    return errors

def cell_spec(entry):
    """Returns the JSON spec of one cell entry, without its layout, constraints and blocker."""
    spec = {
        "archives": entry.archives,
        "directory": entry.directory,
        "release": entry.release,
        "runtime": entry.runtime,
    }
    if entry.needs != None:
        spec["needs"] = entry.needs
    return spec

def canonical_constraints(constraints):
    """Returns the canonical, sorted labels of one constraint list."""
    return sorted([str(Label(constraint)) for constraint in constraints])

def cell_constraints(tags = []):
    """Returns the constraint values of each pinned cell, replaced by those of the qt.cell tag of the same name."""
    return PINNED_CONSTRAINTS | {tag.name: list(tag.constraints) for tag in tags}

def _is_cell_name(value):
    if value == "":
        return False
    for index in range(len(value)):
        if value[index] not in _NAME:
            return False
    return True

def consumer_cells(tags):
    """Returns the consumer cells decoded from qt.cell tags, and one error string per rejected tag."""
    cells = {}
    errors = []
    seen = {}
    reserved = hub_targets() + ["cxx_qt"]
    for tag in tags:
        where = "cell '" + tag.name + "'"
        before = len(errors)
        if not _is_cell_name(tag.name):
            errors.append(where + " name is not made of lowercase letters, digits and '_'")
        elif tag.name in reserved:
            errors.append(where + " name is taken by a @" + HUB_NAME + " target")
        if tag.name in seen:
            errors.append(where + " is declared twice")
        seen[tag.name] = True
        if tag.layout not in LAYOUTS:
            errors.append(where + " layout '" + tag.layout + "' is not one of " + ", ".join(sorted(LAYOUTS.keys())))
        data = json.decode(tag.spec, None)
        if type(data) != "dict":
            errors.append(where + " spec is not a JSON object")
        if len(errors) > before:
            continue
        entry, failures = cell_from_json(tag.name, data, LAYOUTS[tag.layout])
        errors.extend(failures)
        if entry != None:
            cells[tag.name] = entry
        if len(tag.constraints) == 0:
            errors.append(where + " names no platform constraints")
    table = effective_cells(cells)
    constraints = cell_constraints(tags)
    for name in sorted(cells.keys()):
        mine = canonical_constraints(constraints[name])
        for other in qualified_cells(table):
            if other != name and canonical_constraints(constraints[other]) == mine:
                errors.append("cell '" + name + "' constraints match cell '" + other + "'; add a constraint that sets it apart")
    return cells, errors

def no_match_error(cells = CELLS):
    """Returns the diagnostic for a platform with no qualified Qt cell."""
    blocked = [cell + " (" + cells[cell].blocker + ")" for cell in sorted(cells.keys()) if cells[cell].blocker != ""]
    return ("rules_dx: no qualified Qt " + QT_VERSION + " cell for this platform; qualified: " +
            ", ".join(qualified_cells(cells)) + "; not qualified: " + "; ".join(blocked))

def unsupported_hosts(constraints):
    """Returns the rules_dx hosts no cell serves, which the hub routes to the unsupported target."""
    served = [canonical_constraints(values) for values in constraints.values()]
    return [
        host
        for host in HOST_PLATFORMS
        if host not in constraints and not [
            cell
            for cell in served
            if not [value for value in cell if value not in canonical_constraints(platform_constraints(host))]
        ]
    ]

def hub_build(cells, rules, constraints = None, no_match = None):
    """Returns the hub BUILD file routing every Qt target to its platform cell."""
    lines = [
        'load("%s", "qt_rust_runtime")' % rules,
        "",
        "qt_rust_runtime(",
        '    name = "cxx_qt",',
        '    core = ":core",',
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ]
    if constraints == None:
        constraints = {cell: PINNED_CONSTRAINTS[cell] for cell in cells}
    if no_match == None:
        no_match = no_match_error()
    for cell in sorted(cells.keys()):
        lines.append("config_setting(")
        lines.append('    name = "%s",' % cell)
        lines.append("    constraint_values = [")
        for constraint in constraints[cell]:
            lines.append('        "%s",' % constraint)
        lines.append("    ],")
        lines.append('    visibility = ["//visibility:public"],')
        lines.append(")")
        lines.append("")
    missing_hosts = unsupported_hosts(constraints)
    if missing_hosts:
        lines.append(render_config_settings({host: platform_constraints(host) for host in missing_hosts}, visibility = ["//visibility:public"]))
        lines.append("")
        lines.append(render_unsupported_target(unsupported("qt")))
        lines.append("")
        lines.insert(0, 'load("%s", "dx_unavailable_tool")' % Label("//core/quality:unavailable_tool.bzl"))
        for tool in QUALITY_TOOLS:
            lines.append("dx_unavailable_tool(")
            lines.append('    name = "%s_unavailable",' % tool)
            lines.append('    tool = "%s",' % tool)
            lines.append(")")
            lines.append("")
    for tool in QUALITY_TOOLS:
        lines.append("alias(")
        lines.append('    name = "%s_tool",' % tool)
        lines.append("    actual = select({")
        for cell in sorted(cells.keys()):
            lines.append('        ":%s": "@%s_%s//:%s",' % (cell, cells[cell], target_module(tool), tool))
        for host in missing_hosts:
            lines.append('        ":%s": ":%s_unavailable",' % (host, tool))
        lines.append("    }, no_match_error = \"%s\")," % no_match)
        lines.append('    visibility = ["//visibility:public"],')
        lines.append(")")
        lines.append("")
    for target in hub_targets():
        lines.append("alias(")
        lines.append('    name = "%s",' % target)
        lines.append("    actual = select({")
        for cell in sorted(cells.keys()):
            lines.append('        ":%s": "@%s_%s//:%s",' % (cell, cells[cell], target_module(target), target))
        for host in missing_hosts:
            lines.append('        ":%s": ":%s",' % (host, UNSUPPORTED_TARGET))
        lines.append("    }, no_match_error = \"%s\")," % no_match)
        lines.append('    visibility = ["//visibility:public"],')
        lines.append(")")
        lines.append("")
    return "\n".join(lines)
