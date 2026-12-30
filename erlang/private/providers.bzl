"""Providers of the Erlang rules, the OTP toolchain and the quality tools. No external loads."""

visibility(["//elixir/private", "//elixir/private/toolchain", "//erlang", "//erlang/private/quality", "//erlang/private/toolchain", "//erlang/tests", "//tools/docs/beam"])

BeamInfo = provider(
    doc = "The compiled beams of one erlang_app and of everything it depends on.",
    fields = {
        "app_name": "The application name.",
        "deps": "depset of .beam files of the dependency applications that plts does not hold.",
        "extra_apps": "List of OTP application names the app lists in extra_applications.",
        "owned": "depset of .beam files this application compiled; a language that compiles to a directory lists the directory.",
        "plts": "List of .plt files the app and its dependencies need on top of the dialyzer tool's PLTs, in analysis order.",
        "plt_apps": "List of application names plts holds.",
        "code": "List of .beam files dialyzer needs on its code path to read the beams of the app and its dependencies (for example the compiler that wrote their debug info).",
    },
)

DialyzerPltInfo = provider(
    doc = "One built PLT.",
    fields = {"plt": "The .plt file."},
)

DialyzerToolInfo = provider(
    doc = "The dialyzer launcher's PLTs, in analysis order.",
    fields = {"plts": "List of .plt files; later PLTs build on earlier ones."},
)

ErlangNifInfo = provider(
    doc = "The native libraries an erlang_app loads from its priv directory.",
    fields = {
        "libraries": "depset of .so (.dll on Windows) files placed at <package>/priv/<name>.so.",
        "objects_lists": "depset of runtime_objects_list.txt files naming the libraries for native coverage.",
    },
)

OtpToolInfo = provider(
    doc = "One OTP program an action runs through its launcher.",
    fields = {
        "files": "depset of the OTP tree.",
    },
)

ErlangAppInfo = provider(
    doc = "One compiled Erlang application and the applications it needs at run time.",
    fields = {
        "app_name": "The application name.",
        "extra_apps": "OTP application names the .app file lists on top of deps.",
        "include": "Public header files.",
        "beam": "The compiled .beam and .appup files, or one ebin directory.",
        "beams": "depset of the .beam files or the ebin directory in beam.",
        "priv": "Files of the priv directory.",
        "license_files": "License files.",
        "srcs": "Source files.",
        "deps": "Every application target this one needs, one per application name.",
        "lib_root": "An ERL_LIBS root that holds only this application, as <lib_root>/<app_name>/{include,ebin,priv}: a struct with one File below it and its path below the output root, which erl_libs_root_path joins; None when the app has no files.",
        "lib_runfiles_root": "lib_root below the runfiles root, as tests find it; empty when lib_root is None.",
        "lib": "depset of the files below lib_root.",
    },
)

def _app_name(target):
    return target[ErlangAppInfo].app_name

def flat_deps(apps):
    """Returns `apps` and their deps, keeping the first target of each application name."""
    seen = {}
    result = []
    for app in apps:
        if _app_name(app) in seen:
            continue
        for target in [app] + app[ErlangAppInfo].deps:
            if _app_name(target) not in seen:
                seen[_app_name(target)] = True
                result.append(target)
    return result

OtpInfo = provider(
    doc = "One relocatable Erlang/OTP installation.",
    fields = {
        "version": "The OTP version.",
        "version_file": "The file at the root of the OTP tree.",
        "tree": "depset of every file of the OTP tree.",
    },
)
