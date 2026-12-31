"""Builds an OCI image from one binary on a pinned distroless base."""

load("@bazel_skylib//lib:paths.bzl", "paths")
load("@dx_pins_data//:dx_python.bzl", _PYTHON_PINS = "DATA")
load("@rules_oci//oci:defs.bzl", "oci_image_index", "oci_load")
load("@rules_pkg//pkg:mappings.bzl", "pkg_files", "strip_prefix")
load("@rules_pkg//pkg:providers.bzl", "PackageFilegroupInfo", "PackageFilesInfo", "PackageSymlinkInfo")
load("@rules_pkg//pkg:tar.bzl", "pkg_tar")
load("//core:platform.bzl", "platform_labels", "platform_transition")
load("//core:resources.bzl", "dx_light_resources")
load("//core:wrapper.bzl", "dx_public_tag")
load("//core/quality:sources.bzl", "single_target")
load("//core/testing:providers.bzl", "display_label")
load(":image_checks.bzl", "oci_image")
load(":interpreter_launch.bzl", "InterpreterInfo", "interpreter_aspect")
load(":program_runfiles.bzl", "ProgramInfo", "native_library_name", "program_aspect")
load(":validate_image.bzl", "IMAGE_APP_BASES", "IMAGE_BASES", "IMAGE_DEFAULT_BASES", "IMAGE_LABEL_PLATFORMS", "IMAGE_RUNTIMES", "image_options_error")

visibility(["//deploy/private/image_demo"])

IMAGE_RUNTIME_LAYOUT = {
    "dotnet": {"include": ["dotnet", "host/", "shared/Microsoft.AspNetCore.App/", "shared/Microsoft.NETCore.App/"], "strip": ""},
    "java": {"drop": ["lib/src.zip"], "include": ["bin/", "conf/", "lib/", "release"], "strip": ""},
    "node": {"include": ["bin/"], "strip": "bin/nodejs/"},
    "python": {
        "drop": ["lib/libpython", "lib/libtcl", "lib/libtk", "lib/tcl", "lib/tk", "lib/itcl", "lib/thread"] + [
            "lib/python{}/{}".format(version, part)
            for version in _PYTHON_PINS["versions"]
            for part in ["config-", "test/"]
        ],
        "include": ["bin/python3", "lib/"],
        "strip": "",
    },
}

def image_binary_name(binary):
    """Returns the target name of a binary label."""
    if ":" in binary:
        return binary.rsplit(":", 1)[1]
    return binary.rsplit("/", 1)[-1]

def image_entrypoint(base, app, main_class = None, runtime = False):
    """Returns the image entrypoint and environment for a base; for python, node and dotnet only the program, which image_app_entrypoint completes."""
    if base == "python":
        return [("/opt/python" if runtime else "/usr") + "/bin/python3"], {"PYTHONPATH": "/app/" + app + ".runfiles/_main"}
    if base == "node":
        return [("/opt/node" if runtime else "/nodejs") + "/bin/node"], {}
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

def image_app_entrypoint(base, program, root, workspace, main):
    """Returns the image entrypoint in which program runs main, a workspace path, from the runfiles in /app of the file root."""
    runfiles = "/app/" + root + ".runfiles"
    options = ["exec", "--additionalprobingpath", runfiles] if base == "dotnet" else []
    return [program] + options + [paths.normalize("%s/%s/%s" % (runfiles, workspace, main))]

def image_main_error(image, binary, main, files, directories):
    """Returns why the image cannot run main, or None: main must be one of files or lie in one of directories, all workspace paths."""
    if not main:
        return "%s: cannot read the main file of %s. Set main to the workspace path of the file to run." % (image, binary)
    path = paths.normalize(main)
    if path in files or [True for directory in directories if path.startswith(directory + "/")]:
        return None
    return "%s: %s is not in the image. Set main to the workspace path of a file in the runfiles of %s." % (image, main, binary)

def image_app_runfile(short_path, runtime_repo):
    """Returns whether a binary runfile goes in the app layer."""
    return not runtime_repo or not short_path.startswith("../" + runtime_repo + "/")

def image_program_link(root, workspace, short_path, program):
    """Returns the path in /app of a runfile that is the program, and the relative link from there to the program."""
    path = paths.normalize("%s.runfiles/%s/%s" % (root, workspace, short_path))
    return path, "../" * path.count("/") + program

_SIDECAR_SUFFIXES = [".launch", "_upstream.launch", ".luaentry", "_upstream.luaentry"]

def image_loads_solib(short_paths):
    """Returns True when a runfile is a shared library in Bazel's solib folder, which only run paths relative to the program's own folder find."""
    return any([path.startswith("_solib_") and native_library_name(path.rpartition("/")[2]) for path in short_paths])

def image_sidecar_link(root, workspace, short_path, program_dirs):
    """Returns the path in /app and the link target of a launcher file that the program reads next to itself, or None."""
    directory, _, basename = short_path.rpartition("/")
    if directory not in program_dirs or basename not in [root + suffix for suffix in _SIDECAR_SUFFIXES]:
        return None
    return basename, paths.normalize("%s.runfiles/%s/%s" % (root, workspace, short_path))

_MainFileInfo = provider(
    doc = "The file a script or .NET binary runs.",
    fields = {"main": "String: its workspace path, or None."},
)

def _main_file_aspect_impl(target, ctx):
    if OutputGroupInfo in target:
        configs = getattr(target[OutputGroupInfo], "runtimeconfig_json", depset()).to_list()
        if configs:
            return [_MainFileInfo(main = configs[0].short_path.removesuffix(".runtimeconfig.json") + ".dll")]
    for name in ["main", "entry_point"]:
        main = getattr(ctx.rule.attr, name, None)
        if type(main) == "Target":
            files = main[DefaultInfo].files.to_list()
            if len(files) == 1 and not files[0].is_directory:
                return [_MainFileInfo(main = files[0].short_path)]
    upstream = single_target(getattr(ctx.rule.attr, "upstream", None))
    if upstream != None and _MainFileInfo in upstream:
        return [upstream[_MainFileInfo]]
    return [_MainFileInfo(main = None)]

_main_file_aspect = aspect(
    implementation = _main_file_aspect_impl,
    attr_aspects = ["upstream"],
    doc = "Collects the file that the binary of an image runs.",
)

_AppInfo = provider(
    doc = "How an image's binary is laid out in /app.",
    fields = {
        "binary": "Label: the binary.",
        "interpreter": "String: path in the image of the interpreter the launcher starts, or None.",
        "links": "Dict of String to String: path in /app to the relative target of a link to the program or to a launcher file in its runfiles.",
        "main": "String: workspace path of the file the binary runs, or None.",
        "root": "String: name of the file in /app that the runfiles folder is named after.",
    },
)

def _for_platform_impl(ctx):
    binary = ctx.attr.binary[0]
    runfiles = binary[DefaultInfo].default_runfiles
    files = binary[DefaultInfo].files.to_list()
    program = binary[ProgramInfo]
    launch = binary[InterpreterInfo]
    same = program.same if program.executable in files and not launch.interpreter else []
    started = launch.interpreter
    lines = launch.lines
    real = None
    program_dirs = {s.short_path.rpartition("/")[0]: True for s in same}
    all_runfiles = runfiles.files.to_list()
    if ctx.attr.native and same and image_loads_solib([f.short_path for f in all_runfiles]) and not any([
        image_sidecar_link(files[0].basename, ctx.workspace_name, f.short_path, program_dirs)
        for f in all_runfiles
    ]):
        real = files[0]
        started = paths.normalize("%s/%s" % (ctx.workspace_name, real.short_path))
        lines = ["program=" + started]
    kept = []
    links = {}
    root = binary.label.name if started else files[0].basename
    for f in all_runfiles:
        sidecar = image_sidecar_link(root, ctx.workspace_name, f.short_path, program_dirs)
        if sidecar:
            links[sidecar[0]] = sidecar[1]
        if f in same and f != real:
            target_name = "%s.runfiles/%s" % (root, started) if real else program.executable.basename
            path, target = image_program_link(root, ctx.workspace_name, f.short_path, target_name)
            links[path] = target
        elif image_app_runfile(f.short_path, ctx.attr.runtime_repo):
            kept.append(f)
    shipped = binary[DefaultInfo].files
    interpreter = None
    if started:
        launcher = ctx.actions.declare_file(ctx.label.name + "/" + root)
        ctx.actions.symlink(output = launcher, target_file = ctx.executable._launcher, is_executable = True)
        descriptor = ctx.actions.declare_file(ctx.label.name + "/" + root + ".launch")
        ctx.actions.write(descriptor, "\n".join(lines) + "\n")
        shipped = depset([launcher, descriptor])
        interpreter = "/app/%s.runfiles/%s" % (root, started)
    return [
        DefaultInfo(
            files = shipped,
            runfiles = ctx.runfiles(
                files = kept,
                symlinks = runfiles.symlinks,
                root_symlinks = runfiles.root_symlinks,
            ),
        ),
        _AppInfo(
            binary = binary.label,
            interpreter = interpreter,
            links = links,
            main = binary[_MainFileInfo].main,
            root = root,
        ),
    ]

_for_platform = rule(
    implementation = _for_platform_impl,
    doc = "Builds one binary for a single Linux platform.",
    attrs = {
        "binary": attr.label(
            doc = "Binary built for the platform.",
            aspects = [program_aspect, _main_file_aspect, interpreter_aspect],
            cfg = platform_transition,
            mandatory = True,
        ),
        "platform": attr.label(
            doc = "Bazel platform the binary is built for.",
            mandatory = True,
        ),
        "runtime_repo": attr.string(doc = "Canonical name of the managed runtime repository left out of the runfiles."),
        "native": attr.bool(doc = "Whether the image starts the executable itself, so one with solib libraries starts from its runfiles, where its run paths find them."),
        "_launcher": attr.label(
            doc = "The native launcher that starts an interpreter, built for the platform.",
            default = Label("@dx_prebuilt//:launcher"),
            executable = True,
            cfg = platform_transition,
        ),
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

def _app_entrypoint_impl(ctx):
    app = ctx.attr.binary[_AppInfo]
    main = ctx.attr.main or app.main
    runfiles = ctx.attr.binary[DefaultInfo].default_runfiles
    files = {link.path: True for link in runfiles.symlinks.to_list()}
    directories = []
    runtime_config = paths.normalize(main).removesuffix(".dll") + ".runtimeconfig.json" if main else None
    runtime_configs = []
    for f in runfiles.files.to_list():
        if f.short_path == runtime_config:
            runtime_configs.append(f)
        if f.is_directory:
            directories.append(f.short_path)
        else:
            files[f.short_path] = True
    error = image_main_error(ctx.attr.image, display_label(app.binary), main, files, directories)
    if error:
        fail(error)
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    entrypoint = image_app_entrypoint(ctx.attr.base, ctx.attr.program, app.root, ctx.workspace_name, main)
    ctx.actions.write(out, "\n".join(entrypoint) + "\n")
    return [
        DefaultInfo(files = depset([out])),
        OutputGroupInfo(runtimeconfig_json = depset(runtime_configs)),
    ]

app_entrypoint = rule(
    implementation = _app_entrypoint_impl,
    doc = "Writes the entrypoint that runs the main file of a python, node or .NET binary, one word per line.",
    attrs = {
        "base": attr.string(doc = "Name of the base image.", mandatory = True, values = IMAGE_APP_BASES),
        "binary": attr.label(
            doc = "The binary built for the platform.",
            mandatory = True,
            providers = [_AppInfo],
        ),
        "image": attr.string(doc = "Label of the image, for messages.", mandatory = True),
        "main": attr.string(doc = "Workspace path of the file to run instead of the binary's own."),
        "program": attr.string(doc = "Path in the image of the interpreter or host that runs the file.", mandatory = True),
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
        "platform": attr.label(doc = "Bazel platform of the image, which the toolchain targets are read for.", mandatory = True),
        "prefix": attr.string(doc = "Directory in the image.", mandatory = True),
        "srcs": attr.label_list(doc = "Targets of the toolchain repository.", allow_files = True, cfg = platform_transition, mandatory = True),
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
            cfg = platform_transition,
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
    args.add_all(ctx.attr.extra_programs, before_each = "--program")
    if ctx.attr.binary and ctx.attr.binary[_AppInfo].interpreter:
        args.add("--program", ctx.attr.binary[_AppInfo].interpreter)
    for layout, name in zip(layouts, ctx.attr.bases.values()):
        args.add("--base", name + "=" + layout.path)
    args.add_all(ctx.files.layers, before_each = "--layer")
    runtime_configs = []
    if ctx.attr.entrypoint:
        runtime_configs = ctx.attr.entrypoint[OutputGroupInfo].runtimeconfig_json.to_list()
    args.add_all(runtime_configs, before_each = "--runtime-config")
    ctx.actions.run(
        executable = ctx.executable._archiver,
        arguments = ["archiver", args],
        inputs = depset(
            layouts + ctx.files.layers + runtime_configs,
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
    doc = "The first base image that has the ELF interpreter, the shared libraries and the .NET frameworks of an image's program.",
    attrs = {
        "binary": attr.label(doc = "The binary built for the platform, whose interpreter must also start.", providers = [_AppInfo]),
        "bases": attr.label_keyed_string_dict(
            doc = "OCI layouts to try in order, with their names.",
            allow_files = True,
            mandatory = True,
        ),
        "entrypoint": attr.label(doc = "The app_entrypoint of the image, whose runtime config names the .NET frameworks that the image needs."),
        "extra_programs": attr.string_list(doc = "Paths in the image of further programs that must start."),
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

def _deduplicated_tar_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".tar")
    args = ctx.actions.args()
    args.add("--hardlink-duplicates")
    args.add(out)
    args.add(ctx.file.tar)
    ctx.actions.run(
        executable = ctx.executable._archiver,
        arguments = ["archiver", args],
        inputs = [ctx.file.tar],
        outputs = [out],
        mnemonic = "DxImageLayer",
        resource_set = dx_light_resources,
        progress_message = "Dx image layer %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

_deduplicated_tar = rule(
    implementation = _deduplicated_tar_impl,
    doc = "A tar in which a file equal to an earlier one is a hard link to it, such as the versioned names of a shared library in runfiles.",
    attrs = {
        "tar": attr.label(doc = "Uncompressed tar.", allow_single_file = [".tar"], mandatory = True),
        "_archiver": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:archiver"),
            executable = True,
        ),
    },
)

def _layer(name, tags, target_compatible_with, testonly, **kwargs):
    pkg_tar(
        name = name + "_files_tar",
        tags = tags + ["manual"],
        target_compatible_with = target_compatible_with,
        testonly = testonly,
        **kwargs,
    )
    _deduplicated_tar(
        name = name,
        tags = tags,
        tar = name + "_files_tar",
        target_compatible_with = target_compatible_with,
        testonly = testonly,
    )

def oci_image_from_binary(name, binary, base = None, platforms = ["linux_x86_64"], tags = None, main = None, main_class = None, runtime = False, structure_tests = [], visibility = None, testonly = None, target_compatible_with = None, extra_binaries = []):
    """Builds an OCI image holding binary, extra_binaries and their runfiles under /app."""
    if type(platforms) == "list":
        platforms = [str(label) for label in platform_labels(platforms)]
    error = image_options_error(binary, base, platforms, main, main_class, runtime, extra_binaries)
    if error != "":
        fail(error + " (in " + native.package_name() + ":" + name + ")")
    app = image_binary_name(binary)
    entrypoint, env = image_entrypoint(base, app, main_class, runtime)
    single = len(platforms) == 1
    image_label = "//%s:%s" % (native.package_name(), name)

    propagated = {"tags": tags or [], "target_compatible_with": target_compatible_with, "testonly": testonly}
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
                **propagated,
            )
            pkg_files(
                name = name + "_files" + suffix,
                srcs = [name + "_jars" + suffix],
                prefix = "/app/lib",
                strip_prefix = strip_prefix.files_only(),
                **propagated,
            )
            pkg_tar(
                name = name + "_layer" + suffix,
                srcs = [name + "_files" + suffix],
                **propagated,
            )
        else:
            _for_platform(
                name = name + "_binary" + suffix,
                binary = binary,
                platform = label,
                runtime_repo = Label(IMAGE_RUNTIMES[base][platform]).repo_name if base in IMAGE_RUNTIMES else "",
                native = base not in IMAGE_APP_BASES,
                **propagated,
            )
            _program_links(
                name = name + "_links" + suffix,
                binary = name + "_binary" + suffix,
                **propagated,
            )
            _layer(
                name = name + "_layer" + suffix,
                srcs = [name + "_binary" + suffix, name + "_links" + suffix],
                include_runfiles = True,
                mode = "0755",
                package_dir = "/app",
                **propagated,
            )
        image_command = entrypoint
        if base in IMAGE_APP_BASES:
            app_entrypoint(
                name = name + "_entrypoint" + suffix,
                base = base,
                binary = name + "_binary" + suffix,
                image = image_label,
                main = main,
                program = entrypoint[0],
                **propagated,
            )
            image_command = name + "_entrypoint" + suffix
        layers = [name + "_layer" + suffix]
        for extra in extra_binaries:
            extra_name = name + "_extra_" + image_binary_name(extra)
            _for_platform(
                name = extra_name + "_binary" + suffix,
                binary = extra,
                platform = label,
                **propagated,
            )
            _program_links(
                name = extra_name + "_links" + suffix,
                binary = extra_name + "_binary" + suffix,
                **propagated,
            )
            _layer(
                name = extra_name + "_layer" + suffix,
                srcs = [extra_name + "_binary" + suffix, extra_name + "_links" + suffix],
                include_runfiles = True,
                mode = "0755",
                package_dir = "/app",
                **propagated,
            )
            layers.append(extra_name + "_layer" + suffix)
        if runtime:
            layout = IMAGE_RUNTIME_LAYOUT[base]
            _runtime_files(
                name = name + "_runtime_files" + suffix,
                srcs = [str(Label(IMAGE_RUNTIMES[base][platform]))],
                drop = layout.get("drop", []),
                include = layout["include"],
                platform = label,
                prefix = "/opt/" + base,
                strip_prefix = layout["strip"],
                **propagated,
            )
            _layer(
                name = name + "_runtime" + suffix,
                srcs = [name + "_runtime_files" + suffix],
                **propagated,
            )
            layers = [name + "_runtime" + suffix] + layers
        bases = ["cc"] if runtime else [base] if base else IMAGE_DEFAULT_BASES
        _image_base(
            name = name + "_base" + suffix,
            image = image_label,
            binary = None if base == "java" else name + "_binary" + suffix,
            bases = {str(Label(IMAGE_BASES[option][platform])): option for option in bases},
            entrypoint = name + "_entrypoint" + suffix if base in IMAGE_APP_BASES else None,
            layers = layers,
            program = entrypoint[0],
            extra_programs = ["/app/" + image_binary_name(extra) for extra in extra_binaries],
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
            tags = (tags or []) if single else (tags or []) + [dx_public_tag(name)],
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
