"""Credential-free release archives for dx deploy."""

load("@bazel_lib//lib:run_binary.bzl", "run_binary")
load("//core:platform.bzl", "platform_identity", "platform_labels", "platforms_transition", "single_platform_attrs")
load("//core:rlocation.bzl", "rlocation_path")
load("//core/testing:providers.bzl", "display_label")
load(":config.bzl", "deploy_attrs", "deploy_config")
load(":deployment.bzl", "tool_deployment")
load(":native_runtime.bzl", "NativeRuntimeInfo")
load(":program_imports.bzl", "ARCHIVER_ATTR", "IMPORTS_ATTRS", "check_program_imports", "native_runtime_ships", "provided_libraries", "shipped_runtimes")
load(":program_runfiles.bzl", "check_program_runfiles", "native_library_name", "program_aspect")
load(":resources.bzl", "DxResourcesInfo")
load(":validate_archive.bzl", "consumer_identity_error")
load(":validate_resources.bzl", "resource_path_error")

visibility(["//deploy/private/release", "//deploy/private/sbom_demo", "//deploy/tests/cross", "//deploy/tests/fixtures/consumer_archive", "//deploy/tests/fixtures/package_imports", "//deploy/tests/fixtures/program_runfiles"])

_HASHER = Label("@dx_prebuilt//dx:hasher")

_VISUAL_CPP_LIBRARIES = ["msvcp140*", "ucrtbased.dll", "vcruntime140*"]

_StageInfo = provider(
    doc = "Staged archive members.",
    fields = {
        "executable": "String: member name of the app executable.",
        "members": "Dict of String to File: archive member name to staged file.",
        "what": "String: the rule and label that error messages name.",
    },
)

def _stage_tarball_impl(ctx):
    """Archives one staged tree with explicit member names."""
    stage = ctx.attr.stage[_StageInfo]
    by_member = stage.members
    for member in by_member:
        if resource_path_error(member) != "":
            fail(stage.what + ": invalid member '" + member + "'")
    out = ctx.outputs.tarball
    args = ctx.actions.args()
    args.use_param_file("@%s", use_always = True)
    args.set_param_file_format("multiline")
    args.add("--members")
    args.add(out.path)
    args.add("--executable", stage.executable)
    for member in sorted(by_member.keys()):
        args.add(member + "=" + by_member[member].path)
    ctx.actions.run(
        executable = ctx.executable._archiver,
        arguments = ["archiver", args],
        inputs = depset(by_member.values()),
        outputs = [out],
        mnemonic = "DxArchive",
        progress_message = "Dx archive %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

_stage_tarball = rule(
    implementation = _stage_tarball_impl,
    doc = "Archives one staged tree as a tarball.",
    attrs = {
        "stage": attr.label(
            doc = "Stage target whose members are archived.",
            mandatory = True,
            providers = [_StageInfo],
        ),
        "tarball": attr.output(
            doc = "The archive to write.",
            mandatory = True,
        ),
    } | ARCHIVER_ATTR,
)

def _archive_stage_impl(ctx):
    """Stages one executable under its own basename, with its runtime libraries beside it."""
    what = "archive_deploy " + str(ctx.label)
    exe = ctx.attr.app[DefaultInfo].files_to_run.executable
    if exe == None:
        fail("archive_deploy " + str(ctx.label) + ": app " +
             str(ctx.attr.app.label) + " has no executable")
    check_program_runfiles(what, ctx.attr.app)
    sources = {exe.basename: exe}
    for info in shipped_runtimes(what, ctx.attr.runtime):
        for member, src in [("notices/" + info.name, info.notice)] + [(file.basename, file) for file in info.files]:
            if member in sources:
                fail(what + ": duplicate member '" + member + "' from runtime " + info.name)
            sources[member] = src
    members = {}
    for member, src in sources.items():
        members[member] = ctx.actions.declare_file(ctx.label.name + "/" + member)
        ctx.actions.symlink(output = members[member], target_file = src)
    return [
        DefaultInfo(files = depset(members.values())),
        OutputGroupInfo(**check_program_imports(ctx, members, _VISUAL_CPP_LIBRARIES + provided_libraries(ctx.attr.runtime))),
        _StageInfo(executable = exe.basename, members = members, what = what),
    ]

_archive_stage = rule(
    implementation = _archive_stage_impl,
    doc = "Stages one executable with its runtime libraries.",
    attrs = {
        "app": attr.label(
            aspects = [program_aspect],
            doc = "Executable target staged under its own basename.",
            mandatory = True,
        ),
    } | IMPORTS_ATTRS,
)

def _archive_app_name_impl(ctx):
    """Writes the app executable basename to a text file."""
    exe = ctx.attr.app[DefaultInfo].files_to_run.executable
    if exe == None:
        fail("archive_deploy " + str(ctx.label) + ": app " +
             str(ctx.attr.app.label) + " has no executable")
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(output = out, content = exe.basename)
    return [DefaultInfo(files = depset([out]))]

_archive_app_name = rule(
    implementation = _archive_app_name_impl,
    doc = "Writes the app executable basename to a text file.",
    attrs = {
        "app": attr.label(
            doc = "Executable target whose basename is written to a file.",
            mandatory = True,
        ),
    },
)

def _single_file(ctx, target):
    """Returns the one file a target provides."""
    files = target[DefaultInfo].files.to_list()
    if len(files) != 1:
        fail("archive_deploy " + str(ctx.label) + ": " + str(target.label) +
             " provides " + str(len(files)) + " files, want exactly one")
    return files[0]

def _archive_config_impl(ctx):
    """Writes the archive deploy config."""
    app = _single_file(ctx, ctx.attr.app_name)
    tarball = _single_file(ctx, ctx.attr.tarball)
    checksum = _single_file(ctx, ctx.attr.checksum)
    return deploy_config(
        ctx,
        "archive",
        {
            "app_rloc": rlocation_path(ctx, app),
            "checksum_rloc": rlocation_path(ctx, checksum),
            "tarball_rloc": rlocation_path(ctx, tarball),
        },
        ctx.runfiles(files = [app, tarball, checksum]),
    )

_archive_config = rule(
    implementation = _archive_config_impl,
    doc = "Writes the archive deploy config.",
    attrs = {
        "app_name": attr.label(mandatory = True, doc = "Text file with the app basename."),
        "checksum": attr.label(mandatory = True, doc = "Tarball sha256 file."),
        "tarball": attr.label(mandatory = True, doc = "Release tarball."),
    },
)

def archive_filenames(name, format = "tar.gz"):
    """Returns the deterministic (archive, checksum) output names."""
    return (name + "." + format, name + "." + format + ".sha256")

def archive_deploy(name, app, build_mode = "release", size_budget = None, sbom = None, tags = None, visibility = None, testonly = False, target_compatible_with = None, runtime = []):
    """Packages one executable and its runtime libraries as a deployable tarball."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    (tarball, checksum) = archive_filenames(name)
    archive_target = name + "_archive"
    checksum_target = name + "_checksum"
    stage_target = name + "_stage"

    _archive_stage(
        name = stage_target,
        app = app,
        runtime = runtime,
        **attrs,
    )

    _stage_tarball(
        name = archive_target,
        stage = ":" + stage_target,
        tarball = tarball,
        **attrs,
    )

    run_binary(
        name = checksum_target,
        srcs = [":" + archive_target],
        outs = [checksum],
        args = ["hasher", "$(execpath :" + archive_target + ")", "$@"],
        tool = _HASHER,
        **attrs,
    )

    app_name_target = name + "_app_name"
    _archive_app_name(
        name = app_name_target,
        app = app,
        **attrs,
    )

    _archive_config(
        name = name + "_config",
        app_name = ":" + app_name_target,
        checksum = ":" + checksum_target,
        tarball = ":" + archive_target,
        **attrs,
    )

    tool_deployment(
        name = name,
        app = app,
        data = [
            ":" + app_name_target,
            ":" + archive_target,
            ":" + checksum_target,
        ],
        artifacts = [":" + archive_target],
        attrs = attrs,
        build_mode = build_mode,
        sbom = sbom,
        size_budget = size_budget,
    )

def consumer_identity_text(name, arch, os, linkage, min_runtime, runtimes = []):
    """Renders the deterministic IDENTITY.txt body for one consumer archive."""
    return ("name: " + name + "\n" +
            "arch: " + arch + "\n" +
            "os: " + os + "\n" +
            "linkage: " + linkage + "\n" +
            "min_runtime: " + min_runtime + "\n" +
            "".join(["runtime: " + record + "\n" for record in sorted(runtimes)]))

def consumer_resource_member(repo, package, name, short_path):
    """Maps one staged resource file to its archive member path, or empty when unmappable."""
    prefix = ("../" + repo + "/" if repo else "") + (package + "/" if package else "") + name + "/"
    if not short_path.startswith(prefix):
        return ""
    rest = short_path[len(prefix):]
    if resource_path_error(rest) != "":
        return ""
    return "resources/" + rest

def _consumer_stage_impl(ctx):
    """Stages one consumer app plus resources, NOTICE and IDENTITY for archiving."""
    id = platform_identity(ctx)
    error = consumer_identity_error(id.cpu, id.os, ctx.attr.linkage, ctx.attr.min_runtime, ctx.attr.format)
    if error != "":
        fail(error + " (in " + str(ctx.label) + ")")
    exe = ctx.attr.app[DefaultInfo].files_to_run.executable
    if exe == None:
        fail("consumer_archive " + str(ctx.label) + ": app " +
             str(ctx.attr.app.label) + " has no executable")
    shipped = depset(transitive = [target[DefaultInfo].files for target in ctx.attr.runtime + ctx.attr.resources] +
                                  [target[DefaultInfo].default_runfiles.files for target in ctx.attr.resources if DxResourcesInfo in target])
    check_program_runfiles("consumer_archive " + str(ctx.label), ctx.attr.app, shipped.to_list(), "runtime or resources")
    if ctx.attr.notice == None:
        fail("consumer_archive " + str(ctx.label) + ": need a license-words file for notice")
    notice_files = ctx.attr.notice[DefaultInfo].files.to_list()
    if len(notice_files) == 0:
        fail("consumer_archive " + str(ctx.label) + ": " +
             display_label(ctx.attr.notice.label) + " provides no files")
    if len(notice_files) != 1:
        fail("consumer_archive " + str(ctx.label) + ": " +
             display_label(ctx.attr.notice.label) + " must provide exactly one file")
    by_member = {}
    app_out = ctx.actions.declare_file(ctx.label.name + "/" + exe.basename)
    ctx.actions.symlink(output = app_out, target_file = exe)
    by_member[exe.basename] = app_out
    reserved = [exe.basename, "LICENSE", "NOTICE", "IDENTITY.txt"]
    runtime = []
    runtime_records = []
    for target in ctx.attr.runtime:
        members = {}
        if NativeRuntimeInfo in target:
            info = target[NativeRuntimeInfo]
            ships = native_runtime_ships("consumer_archive " + str(ctx.label), target)
            runtime_records.append(" ".join([info.name, info.version, info.redistribution]))
            if not ships:
                continue
            members["notices/" + info.name] = info.notice
            files = info.files
        else:
            files = target[DefaultInfo].files.to_list()
            if len(files) == 0:
                fail("consumer_archive " + str(ctx.label) + ": " +
                     display_label(target.label) + " provides no files")
            for src in files:
                if native_library_name(src.basename):
                    fail("consumer_archive " + str(ctx.label) + ": native library '" +
                         src.basename + "' from " + display_label(target.label) +
                         " needs native_runtime metadata (version, source, notice)")
        for src in files:
            if src.basename in members:
                fail("consumer_archive " + str(ctx.label) + ": duplicate member '" +
                     src.basename + "' from runtime " + display_label(target.label))
            members[src.basename] = src
        for member, src in members.items():
            if member in reserved or member in by_member:
                fail("consumer_archive " + str(ctx.label) + ": duplicate member '" +
                     member + "' from runtime " + display_label(target.label))
            out = ctx.actions.declare_file(ctx.label.name + "/" + member)
            ctx.actions.symlink(output = out, target_file = src)
            by_member[member] = out
            runtime.append(member)
    for target in ctx.attr.resources:
        files = target[DefaultInfo].files.to_list()
        if len(files) == 0:
            fail("consumer_archive " + str(ctx.label) + ": " +
                 display_label(target.label) + " provides no files")
        for src in files:
            member = consumer_resource_member(
                target.label.repo_name,
                target.label.package,
                target.label.name,
                src.short_path,
            )
            if member == "":
                fail("consumer_archive " + str(ctx.label) + ": cannot map " +
                     src.short_path + " from " + display_label(target.label))
            if member in by_member:
                fail("consumer_archive " + str(ctx.label) + ": duplicate member '" +
                     member + "' from " + display_label(target.label))
            out = ctx.actions.declare_file(ctx.label.name + "/" + member)
            ctx.actions.symlink(output = out, target_file = src)
            by_member[member] = out
    notice_out = ctx.actions.declare_file(ctx.label.name + "/NOTICE")
    ctx.actions.symlink(output = notice_out, target_file = notice_files[0])
    by_member["NOTICE"] = notice_out
    if ctx.attr.license_file != None:
        license_files = ctx.attr.license_file[DefaultInfo].files.to_list()
        if len(license_files) != 1:
            fail("consumer_archive " + str(ctx.label) + ": " +
                 display_label(ctx.attr.license_file.label) + " must provide exactly one file")
        license_out = ctx.actions.declare_file(ctx.label.name + "/LICENSE")
        ctx.actions.symlink(output = license_out, target_file = license_files[0])
        by_member["LICENSE"] = license_out
    identity_out = ctx.actions.declare_file(ctx.label.name + "/IDENTITY.txt")
    ctx.actions.write(
        output = identity_out,
        content = consumer_identity_text(
            ctx.attr.archive_name,
            id.cpu,
            id.os,
            ctx.attr.linkage,
            ctx.attr.min_runtime,
            runtime_records,
        ),
    )
    by_member["IDENTITY.txt"] = identity_out
    groups = {}
    if ctx.attr.check_imports:
        checked = [exe.basename] + [member for member in runtime if native_library_name(member)]
        groups = check_program_imports(ctx, by_member, provided_libraries(ctx.attr.runtime), checked)
    return [
        DefaultInfo(files = depset(by_member.values())),
        OutputGroupInfo(**groups),
        _StageInfo(executable = exe.basename, members = by_member, what = "consumer_archive " + str(ctx.label)),
    ]

def consumer_stage_rule(cfg):
    """Returns the rule that stages a consumer archive after the incoming transition cfg."""
    return rule(
        implementation = _consumer_stage_impl,
        cfg = cfg,
        doc = "Stages one consumer app with resources, NOTICE and IDENTITY.",
        attrs = {
            "app": attr.label(
                aspects = [program_aspect],
                doc = "Consumer app executable target packaged into the archive.",
                mandatory = True,
            ),
            "archive_name": attr.string(
                doc = "Archive name recorded in IDENTITY.txt.",
                mandatory = True,
            ),
            "check_imports": attr.bool(
                doc = "Fail the build when the app or a runtime member imports a library that is neither shipped, a system import nor provided by an os_supplied runtime.",
                default = True,
            ),
            "format": attr.string(doc = "Archive format, tar.gz or zip.", default = "tar.gz"),
            "license_file": attr.label(
                doc = "Optional license file packaged as LICENSE, exactly one file.",
                allow_files = True,
            ),
            "linkage": attr.string(
                doc = "Linkage mode, either static or dynamic, recorded in IDENTITY.txt.",
                mandatory = True,
            ),
            "min_runtime": attr.string(
                doc = "Minimum runtime version recorded in IDENTITY.txt.",
                mandatory = True,
            ),
            "notice": attr.label(
                doc = "License file packaged as NOTICE, exactly one file.",
                allow_files = True,
            ),
            "resources": attr.label_list(
                doc = "Resource targets packaged under derived member paths.",
                allow_files = True,
            ),
            "runtime": attr.label_list(
                doc = "Runtime library targets packaged beside the app executable.",
                allow_files = True,
            ),
        } | ARCHIVER_ATTR | single_platform_attrs("consumer_archive"),
    )

_consumer_stage = consumer_stage_rule(platforms_transition(single = "consumer_archive"))

def consumer_archive_targets(stage_rule, stage_compatible_with, name, app, min_runtime, linkage = "dynamic", resources = [], runtime = [], notice = None, license_file = None, check_imports = True, format = "tar.gz", platforms = [], tags = None, target_compatible_with = None, visibility = None, testonly = None):
    """Declares the targets of one consumer archive; platforms holds labels and stage_compatible_with applies after the transition of stage_rule."""
    (tarball, checksum) = archive_filenames(name, format)
    stage_target = name + "_stage"
    archive_target = name + "_archive"
    checksum_target = name + "_checksum"

    stage_rule(
        name = stage_target,
        app = app,
        archive_name = name,
        check_imports = check_imports,
        format = format,
        linkage = linkage,
        min_runtime = min_runtime,
        license_file = license_file,
        notice = notice,
        platforms = platforms,
        resources = resources,
        runtime = runtime,
        tags = tags,
        target_compatible_with = stage_compatible_with + (target_compatible_with or []),
        testonly = testonly,
    )

    _stage_tarball(
        name = archive_target,
        stage = ":" + stage_target,
        tags = tags,
        tarball = tarball,
        target_compatible_with = target_compatible_with,
        testonly = testonly,
        visibility = visibility,
    )

    native.alias(
        name = name,
        actual = ":" + archive_target,
        tags = tags,
        target_compatible_with = target_compatible_with,
        testonly = testonly,
        visibility = visibility,
    )

    run_binary(
        name = checksum_target,
        srcs = [":" + archive_target],
        outs = [checksum],
        args = ["hasher", "$(execpath :" + archive_target + ")", "$@"],
        tool = _HASHER,
        tags = tags,
        target_compatible_with = target_compatible_with,
        testonly = testonly,
        visibility = visibility,
    )

def consumer_archive(name, app, min_runtime, linkage = "dynamic", resources = [], runtime = [], notice = None, license_file = None, check_imports = True, format = "tar.gz", platforms = [], tags = None, target_compatible_with = None, visibility = None, testonly = None):
    """Packages one consumer app as an archive with a sha256 file."""
    consumer_archive_targets(
        _consumer_stage,
        [],
        name,
        app,
        min_runtime,
        linkage = linkage,
        resources = resources,
        runtime = runtime,
        notice = notice,
        license_file = license_file,
        check_imports = check_imports,
        format = format,
        platforms = [str(label) for label in platform_labels(platforms)],
        tags = tags,
        target_compatible_with = target_compatible_with,
        visibility = visibility,
        testonly = testonly,
    )
