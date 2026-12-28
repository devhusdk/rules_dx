"""Builds an OCI image from one binary on a pinned distroless base."""

load("@bazel_skylib//lib:paths.bzl", "paths")
load("@rules_oci//oci:defs.bzl", "oci_image_index", "oci_load")
load("@rules_pkg//pkg:mappings.bzl", "pkg_files", "strip_prefix")
load("@rules_pkg//pkg:providers.bzl", "PackageFilegroupInfo", "PackageFilesInfo", "PackageSymlinkInfo")
load("@rules_pkg//pkg:tar.bzl", "pkg_tar")
load("//core:platform.bzl", "msvc_crt_static_flag", "platform_labels")
load("//core:resources.bzl", "dx_light_resources")
load("//core/quality:sources.bzl", "single_target")
load(":image_checks.bzl", "oci_image")
load(":program_runfiles.bzl", "ProgramInfo", "program_aspect")
load(":validate_image.bzl", "IMAGE_BASES", "IMAGE_DEFAULT_BASES", "IMAGE_LABEL_PLATFORMS", "IMAGE_RUNTIMES", "image_options_error")

visibility(["//deploy/private/image_demo"])

IMAGE_RUNTIME_LAYOUT = {
    "dotnet": {"include": ["dotnet", "host/", "shared/Microsoft.NETCore.App/"], "strip": ""},
    "java": {"drop": ["lib/src.zip"], "include": ["bin/", "conf/", "lib/", "release"], "strip": ""},
    "node": {"include": ["bin/"], "strip": "bin/nodejs/"},
    "python": {
        "drop": ["lib/libpython", "lib/libtcl", "lib/libtk", "lib/tcl", "lib/tk", "lib/itcl", "lib/thread", "lib/python3.12/config-", "lib/python3.12/test/"],
        "include": ["bin/python3", "lib/"],
        "strip": "",
    },
}

def image_binary_name(binary):
    """Returns the target name of a binary label."""
    if ":" in binary:
        return binary.rsplit(":", 1)[1]
    return binary.rsplit("/", 1)[-1]

def image_default_main(base, binary, package):
    """Returns the entry script a python or node binary label implies, or None."""
    ext = {"python": ".py", "node": ".js"}.get(base)
    if not ext:
        return None
    pkg = package
    if binary.startswith("//"):
        label = binary[2:]
        pkg = label.split(":")[0] if ":" in label else label
    elif not binary.startswith(":"):
        return None
    name = image_binary_name(binary)
    return (pkg + "/" if pkg else "") + name + ext

def image_entrypoint(base, app, main = None, main_class = None, runtime = False):
    """Returns the image entrypoint and environment for a base; for dotnet only the host, which image_dotnet_entrypoint completes."""
    if base == "python":
        root = "/app/" + app + ".runfiles/_main"
        return [("/opt/python" if runtime else "/usr") + "/bin/python3", root + "/" + main], {"PYTHONPATH": root}
    if base == "node":
        return [("/opt/node" if runtime else "/nodejs") + "/bin/node", "/app/" + app + ".runfiles/_main/" + main], {}
    if base == "dotnet":
        if runtime:
            return ["/opt/dotnet/dotnet"], {
                "DOTNET_ROOT": "/opt/dotnet",
                "DOTNET_SYSTEM_GLOBALIZATION_INVARIANT": "1",
            }
        return ["/usr/bin/dotnet"], {}
    if base == "java":
        return [("/opt/java" if runtime else "/usr") + "/bin/java", "-cp", "/app/lib/*", main_class or "@/app/lib/main.args"], {}
    return ["/app/" + app], {}

def image_dotnet_entrypoint(host, root, workspace, runtime_config = None, main = ""):
    """Returns the image entrypoint that runs main, or else the assembly next to runtime_config, from the runfiles in /app of the file root."""
    runfiles = "/app/" + root + ".runfiles"
    assembly = main or runtime_config.removesuffix(".runtimeconfig.json") + ".dll"
    return [host, "exec", "--additionalprobingpath", runfiles, paths.normalize("%s/%s/%s" % (runfiles, workspace, assembly))]

_EXTRA_RUSTC_FLAG = str(Label("@rules_rust//rust/settings:extra_rustc_flag"))

def _platform_transition_impl(settings, attr):
    return {
        "//command_line_option:platforms": str(attr.platform),
        _EXTRA_RUSTC_FLAG: [flag for flag in settings[_EXTRA_RUSTC_FLAG] if not msvc_crt_static_flag(flag)],
    }

_platform_transition = transition(
    implementation = _platform_transition_impl,
    inputs = [_EXTRA_RUSTC_FLAG],
    outputs = ["//command_line_option:platforms", _EXTRA_RUSTC_FLAG],
)

def image_app_runfile(short_path, runtime_repo):
    """Returns whether a binary runfile goes in the app layer."""
    return not runtime_repo or not short_path.startswith("../" + runtime_repo + "/")

def image_program_link(root, workspace, short_path, program):
    """Returns the path in /app of a runfile that is the program, and the relative link from there to the program."""
    path = paths.normalize("%s.runfiles/%s/%s" % (root, workspace, short_path))
    return path, "../" * path.count("/") + program

_AppInfo = provider(
    doc = "How an image's binary is laid out in /app.",
    fields = {
        "links": "Dict of String to String: path in /app of a runfile that is the program itself to the relative link target.",
        "root": "String: name of the file in /app that the runfiles folder is named after.",
        "runtime_config": "File: the .runtimeconfig.json of a .NET binary, or None.",
    },
)

def _for_platform_impl(ctx):
    binary = ctx.attr.binary[0]
    runfiles = binary[DefaultInfo].default_runfiles
    files = binary[DefaultInfo].files.to_list()
    program = binary[ProgramInfo]
    same = program.same if program.executable in files else []
    kept = []
    links = {}
    root = files[0].basename
    runtime_configs = []
    if OutputGroupInfo in binary:
        runtime_configs = getattr(binary[OutputGroupInfo], "runtimeconfig_json", depset()).to_list()
    for f in runfiles.files.to_list():
        if f in same:
            path, target = image_program_link(root, ctx.workspace_name, f.short_path, program.executable.basename)
            links[path] = target
        elif image_app_runfile(f.short_path, ctx.attr.runtime_repo):
            kept.append(f)
    return [
        DefaultInfo(
            files = binary[DefaultInfo].files,
            runfiles = ctx.runfiles(
                files = kept,
                symlinks = runfiles.symlinks,
                root_symlinks = runfiles.root_symlinks,
            ),
        ),
        _AppInfo(
            links = links,
            root = root,
            runtime_config = runtime_configs[0] if runtime_configs else None,
        ),
    ]

_for_platform = rule(
    implementation = _for_platform_impl,
    doc = "Builds one binary for a single Linux platform.",
    attrs = {
        "binary": attr.label(
            doc = "Binary built for the platform.",
            aspects = [program_aspect],
            cfg = _platform_transition,
            mandatory = True,
        ),
        "platform": attr.label(
            doc = "Bazel platform the binary is built for.",
            mandatory = True,
        ),
        "runtime_repo": attr.string(doc = "Canonical name of the managed runtime repository left out of the runfiles."),
    },
)

def _program_links_impl(ctx):
    links = ctx.attr.binary[_AppInfo].links
    return [
        DefaultInfo(),
        PackageFilegroupInfo(
            pkg_dirs = [],
            pkg_files = [],
            pkg_symlinks = [
                (PackageSymlinkInfo(attributes = {"mode": "0777"}, destination = path, target = target), ctx.label)
                for path, target in links.items()
            ],
        ),
    ]

_program_links = rule(
    implementation = _program_links_impl,
    doc = "Links the program's paths in the runfiles to the one copy in /app.",
    attrs = {
        "binary": attr.label(
            doc = "The binary built for the platform.",
            mandatory = True,
            providers = [_AppInfo],
        ),
    },
)

def _dotnet_entrypoint_impl(ctx):
    app = ctx.attr.binary[_AppInfo]
    if not ctx.attr.main and not app.runtime_config:
        fail("%s: %s has no .runtimeconfig.json; set main on oci_image_from_binary to the workspace path of the assembly" % (ctx.label.name, ctx.attr.binary.label))
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    entrypoint = image_dotnet_entrypoint(
        ctx.attr.host,
        app.root,
        ctx.workspace_name,
        app.runtime_config.short_path if app.runtime_config else None,
        ctx.attr.main,
    )
    ctx.actions.write(out, "\n".join(entrypoint) + "\n")
    return [DefaultInfo(files = depset([out]))]

_dotnet_entrypoint = rule(
    implementation = _dotnet_entrypoint_impl,
    doc = "Writes the entrypoint that runs the assembly of a .NET binary, one word per line.",
    attrs = {
        "binary": attr.label(
            doc = "The binary built for the platform.",
            mandatory = True,
            providers = [_AppInfo],
        ),
        "host": attr.string(doc = "Path in the image of the dotnet host.", mandatory = True),
        "main": attr.string(doc = "Workspace path of the assembly to run instead of the binary's own."),
    },
)

def image_runtime_dest(path, layout, prefix):
    """Returns where a toolchain file lands in the image, or None when the layer leaves it out."""
    if not path.startswith(layout["strip"]):
        return None
    path = path[len(layout["strip"]):]
    for drop in layout.get("drop", []):
        if path.startswith(drop):
            return None
    for keep in layout["include"]:
        if path == keep or (keep.endswith("/") and path.startswith(keep)):
            return prefix + "/" + path
    return None

def _runtime_files_impl(ctx):
    layout = {"drop": ctx.attr.drop, "include": ctx.attr.include, "strip": ctx.attr.strip_prefix}
    dest_src_map = {}
    for target in ctx.attr.srcs:
        files = depset(transitive = [target[DefaultInfo].files, target[DefaultInfo].default_runfiles.files])
        for f in files.to_list():
            parts = f.short_path.split("/")
            if parts[0] != "..":
                continue
            dest = image_runtime_dest("/".join(parts[2:]), layout, ctx.attr.prefix)
            if dest:
                dest_src_map[dest] = f
    return [
        PackageFilesInfo(attributes = {"mode": "0755"}, dest_src_map = dest_src_map),
        DefaultInfo(files = depset(dest_src_map.values())),
    ]

_runtime_files = rule(
    implementation = _runtime_files_impl,
    doc = "Maps the files of a toolchain repository to paths under prefix in an image.",
    attrs = {
        "drop": attr.string_list(doc = "Path prefixes left out."),
        "include": attr.string_list(doc = "Paths kept; a trailing / keeps a directory."),
        "prefix": attr.string(doc = "Directory in the image.", mandatory = True),
        "srcs": attr.label_list(doc = "Targets of the toolchain repository.", allow_files = True, mandatory = True),
        "strip_prefix": attr.string(doc = "Leading path removed before matching."),
    },
)

MainClassInfo = provider(
    doc = "The main class of a Java binary.",
    fields = {"main_class": "Main class name, or empty."},
)

def _main_class_aspect_impl(_target, ctx):
    main_class = getattr(ctx.rule.attr, "main_class", "")
    if main_class:
        return [MainClassInfo(main_class = main_class)]
    upstream = getattr(ctx.rule.attr, "upstream", None)
    if upstream != None:
        upstream = single_target(upstream)
        if upstream != None and MainClassInfo in upstream:
            return [upstream[MainClassInfo]]
    return [MainClassInfo(main_class = "")]

_main_class_aspect = aspect(
    implementation = _main_class_aspect_impl,
    attr_aspects = ["upstream"],
    doc = "Collects the main class of the java_binary an image wraps.",
)

def _jars_for_platform_impl(ctx):
    binary = ctx.attr.binary[0]
    runfiles = binary[DefaultInfo].default_runfiles.files.to_list()
    files = [f for f in runfiles if f.extension == "jar" and f.basename != "jrt-fs.jar"]
    if ctx.attr.read_main_class:
        main_class = binary[MainClassInfo].main_class
        if not main_class:
            fail(ctx.label.name + ": " + str(binary.label) + " has no main_class; set main_class on oci_image_from_binary")
        argfile = ctx.actions.declare_file(ctx.label.name + "/main.args")
        ctx.actions.write(argfile, main_class + "\n")
        files.append(argfile)
    return [DefaultInfo(files = depset(files))]

_jars_for_platform = rule(
    implementation = _jars_for_platform_impl,
    doc = "Collects the runtime jars of a Java binary built for a single Linux platform.",
    attrs = {
        "binary": attr.label(
            doc = "Java binary built for the platform.",
            aspects = [_main_class_aspect],
            cfg = _platform_transition,
            mandatory = True,
        ),
        "read_main_class": attr.bool(
            doc = "Whether to write the binary's main class to main.args next to the jars.",
        ),
        "platform": attr.label(
            doc = "Bazel platform the binary is built for.",
            mandatory = True,
        ),
    },
)

def _image_base_impl(ctx):
    layouts = [base[DefaultInfo].files.to_list()[0] for base in ctx.attr.bases]
    default = len(layouts) > 1
    out = ctx.actions.declare_directory(ctx.label.name) if default else ctx.actions.declare_file(ctx.label.name + ".ok")
    args = ctx.actions.args()
    args.use_param_file("@%s", use_always = True)
    args.set_param_file_format("multiline")
    args.add("--image-base" if default else "--image-check")
    args.add(out.path)
    args.add(ctx.attr.image)
    args.add(ctx.attr.program)
    for layout, name in zip(layouts, ctx.attr.bases.values()):
        args.add("--base", name + "=" + layout.path)
    args.add_all(ctx.files.layers, before_each = "--layer")
    ctx.actions.run(
        executable = ctx.executable._archiver,
        arguments = ["archiver", args],
        inputs = depset(
            layouts + ctx.files.layers,
            transitive = [base[DefaultInfo].default_runfiles.files for base in ctx.attr.bases],
        ),
        outputs = [out],
        mnemonic = "DxImageBase",
        resource_set = dx_light_resources,
        progress_message = "Dx check image base %{label}",
    )
    if default:
        return [DefaultInfo(files = depset([out]))]
    return [
        DefaultInfo(
            files = depset(layouts),
            runfiles = ctx.runfiles(layouts).merge(ctx.attr.bases.keys()[0][DefaultInfo].default_runfiles),
        ),
        OutputGroupInfo(_validation = depset([out])),
    ]

_image_base = rule(
    implementation = _image_base_impl,
    doc = "The first base image that has the ELF interpreter and the shared libraries of an image's program.",
    attrs = {
        "bases": attr.label_keyed_string_dict(
            doc = "OCI layouts to try in order, with their names.",
            allow_files = True,
            mandatory = True,
        ),
        "image": attr.string(doc = "Label of the image, for messages.", mandatory = True),
        "layers": attr.label_list(doc = "Layers on top of the base.", allow_files = [".tar"], mandatory = True),
        "program": attr.string(doc = "Path in the image of the program its entrypoint runs.", mandatory = True),
        "_archiver": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:archiver"),
            executable = True,
        ),
    },
)

def oci_image_from_binary(name, binary, base = None, platforms = ["linux_x86_64"], tags = None, main = None, main_class = None, runtime = False, structure_tests = [], visibility = None, testonly = None, target_compatible_with = None):
    """Builds an OCI image holding binary and its runfiles under /app."""
    if not main and type(binary) == "string":
        main = image_default_main(base, binary, native.package_name())
    if type(platforms) == "list":
        platforms = [str(label) for label in platform_labels(platforms)]
    error = image_options_error(binary, base, platforms, main, main_class, runtime)
    if error != "":
        fail(error + " (in " + native.package_name() + ":" + name + ")")
    app = image_binary_name(binary)
    entrypoint, env = image_entrypoint(base, app, main, main_class, runtime)
    single = len(platforms) == 1

    images = []
    for label in platforms:
        platform = IMAGE_LABEL_PLATFORMS[label]
        suffix = "" if single else "_" + platform.split("/")[1]
        if base == "java":
            _jars_for_platform(
                name = name + "_jars" + suffix,
                binary = binary,
                platform = label,
                read_main_class = not main_class,
            )
            pkg_files(
                name = name + "_files" + suffix,
                srcs = [name + "_jars" + suffix],
                prefix = "/app/lib",
                strip_prefix = strip_prefix.files_only(),
            )
            pkg_tar(
                name = name + "_layer" + suffix,
                srcs = [name + "_files" + suffix],
            )
        else:
            _for_platform(
                name = name + "_binary" + suffix,
                binary = binary,
                platform = label,
                runtime_repo = Label(IMAGE_RUNTIMES[base][platform]).repo_name if base in IMAGE_RUNTIMES else "",
            )
            _program_links(
                name = name + "_links" + suffix,
                binary = name + "_binary" + suffix,
            )
            pkg_tar(
                name = name + "_layer" + suffix,
                srcs = [name + "_binary" + suffix, name + "_links" + suffix],
                include_runfiles = True,
                mode = "0755",
                package_dir = "/app",
            )
        image_command = entrypoint
        if base == "dotnet":
            _dotnet_entrypoint(
                name = name + "_entrypoint" + suffix,
                binary = name + "_binary" + suffix,
                host = entrypoint[0],
                main = main,
            )
            image_command = name + "_entrypoint" + suffix
        layers = [name + "_layer" + suffix]
        if runtime:
            layout = IMAGE_RUNTIME_LAYOUT[base]
            _runtime_files(
                name = name + "_runtime_files" + suffix,
                srcs = [str(Label(IMAGE_RUNTIMES[base][platform]))],
                drop = layout.get("drop", []),
                include = layout["include"],
                prefix = "/opt/" + base,
                strip_prefix = layout["strip"],
            )
            pkg_tar(
                name = name + "_runtime" + suffix,
                srcs = [name + "_runtime_files" + suffix],
            )
            layers = [name + "_runtime" + suffix] + layers
        bases = ["cc"] if runtime else [base] if base else IMAGE_DEFAULT_BASES
        _image_base(
            name = name + "_base" + suffix,
            image = "//%s:%s" % (native.package_name(), name),
            bases = {str(Label(IMAGE_BASES[option][platform])): option for option in bases},
            layers = layers,
            program = entrypoint[0],
            tags = tags or [],
            target_compatible_with = target_compatible_with,
            testonly = testonly,
        )
        image = name if single else name + "_image" + suffix
        oci_image(
            name = image,
            base = name + "_base" + suffix,
            entrypoint = image_command,
            env = env,
            structure_tests = structure_tests,
            tags = (tags or []) if single else (tags or []) + ["dx-public-" + name],
            tars = layers,
            target_compatible_with = target_compatible_with,
            testonly = testonly,
            user = "65532",
            visibility = visibility if single else None,
        )
        images.append(image)

    oci_load(
        name = name + "_load",
        image = images[0],
        repo_tags = [name + ":latest"],
        tags = tags or [],
        target_compatible_with = target_compatible_with,
        testonly = testonly,
        visibility = visibility,
    )

    if single:
        return

    oci_image_index(
        name = name,
        images = images,
        tags = tags or [],
        target_compatible_with = target_compatible_with,
        testonly = testonly,
        visibility = visibility,
    )
