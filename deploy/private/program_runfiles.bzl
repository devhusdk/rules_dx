"""Fails a package that ships one program without the runfiles it needs."""

load("//core:platform_key.bzl", "SHARED_LIBRARY_SUFFIXES")
load("//core/testing:providers.bzl", "display_label")

visibility(["//appimage/private"])

_COPY_MNEMONICS = ["DxCopyExecutable", "ExecutableSymlink", "Symlink"]

_SHOWN = 5

ProgramInfo = provider(
    doc = "What the runfiles check knows about one program.",
    fields = {
        "data": "Depset of File: the files of the program's data attributes.",
        "executable": "File: the executable, or None.",
        "same": "List of File: the executable and the files it is a link or a copy of.",
    },
)

def _targets(attr, name):
    value = getattr(attr, name, None)
    return [dep for dep in (value if type(value) == "list" else [value]) if type(dep) == "Target"]

def _program_aspect_impl(target, ctx):
    executable = target[DefaultInfo].files_to_run.executable
    same = [executable] if executable != None else []
    data = [dep[DefaultInfo].files for dep in _targets(ctx.rule.attr, "data")]
    for action in target.actions:
        if executable != None and action.mnemonic in _COPY_MNEMONICS and executable in action.outputs.to_list():
            same.extend(action.inputs.to_list())
    for name in ["binary", "upstream"]:
        for dep in _targets(ctx.rule.attr, name):
            info = dep[ProgramInfo]
            data.append(info.data)
            if info.executable in same:
                same.extend(info.same)
    return [ProgramInfo(data = depset(transitive = data), executable = executable, same = same)]

program_aspect = aspect(
    implementation = _program_aspect_impl,
    attr_aspects = ["binary", "upstream"],
    doc = "Collects the data files of a program and the files its executable is a link or a copy of.",
)

def native_library_name(basename):
    """Returns True when basename is a native library: a .dll, .dylib, .so or .so.<n> file."""
    if basename.endswith(SHARED_LIBRARY_SUFFIXES):
        return True
    (stem, sep, version) = basename.rpartition(".so.")
    return stem != "" and sep != "" and version.replace(".", "").isdigit()

def _missing_runfiles(program, shipped):
    """Returns the runfiles from the program's repository or its data that are neither native libraries nor shipped; a source file needs none."""
    if ProgramInfo not in program:
        return []
    info = program[ProgramInfo]
    known = {file: True for file in info.same + shipped}
    data = {file: True for file in info.data.to_list()}
    runfiles = program[DefaultInfo].default_runfiles
    links = runfiles.symlinks.to_list() + runfiles.root_symlinks.to_list()
    return [
        file
        for file in depset([link.target_file for link in links], transitive = [runfiles.files]).to_list()
        if file not in known and
           (file in data or file.owner.repo_name == program.label.repo_name) and
           not native_library_name(file.basename) and ".framework/" not in file.short_path
    ]

def check_program_runfiles(what, program, shipped = [], ship_in = ""):
    """Fails when program needs runfiles that the package does not ship."""
    missing = _missing_runfiles(program, shipped)
    if not missing:
        return
    names = [file.short_path for file in missing[:_SHOWN]]
    if len(missing) > _SHOWN:
        names.append("and %d more" % (len(missing) - _SHOWN))
    fail("%s: %s needs files at run time that the package leaves out: %s. %soci_image_from_binary packages a program with all its files." % (
        what,
        display_label(program.label),
        ", ".join(names),
        "List them in " + ship_in + " if the program finds them there. " if ship_in else "",
    ))
