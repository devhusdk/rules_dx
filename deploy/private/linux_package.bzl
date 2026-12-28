"""Builds deb, rpm and apk packages with nfpm and attaches them to a GitHub release."""

load("//core:platform.bzl", "platform_identity", "platform_labels", "platforms_transition", "single_platform_attrs")
load("//core:platform_key.bzl", "arch_name")
load(":config.bzl", "deploy_attrs", "deploy_identity")
load(":github.bzl", "github_deploy")
load(":program_imports.bzl", "IMPORTS_ATTRS", "check_program_imports", "provided_libraries", "shipped_runtimes")
load(":program_runfiles.bzl", "check_program_runfiles", "program_aspect")
load(":validate_linux_package.bzl", "LINUX_PACKAGE_FORMATS", "linux_package_arch_error", "linux_package_dst_error", "linux_package_formats_error", "linux_package_name_error", "linux_package_version_error")

visibility(["//deploy/tests/fixtures/linux_package", "//deploy/tests/fixtures/package_imports", "//deploy/tests/fixtures/program_runfiles"])

def linux_package_filename(package, version, arch, fmt):
    """Returns the file name of one built package."""
    return package + "_" + version + "_" + arch + "." + fmt

_MTIME = "1980-01-01T00:00:00Z"

def linux_package_config(package, version, arch, maintainer, description, contents):
    """Renders the nfpm config; JSON is valid YAML."""
    return json.encode({
        "arch": arch,
        "contents": contents,
        "description": description,
        "maintainer": maintainer,
        "mtime": _MTIME,
        "name": package,
        "platform": "linux",
        "rpm": {"buildhost": "localhost"},
        "version": version,
    })

def _is_program(target):
    """Returns whether a target is built to run; a plain file also names itself as its executable."""
    return target[DefaultInfo].files_to_run.repo_mapping_manifest != None

def _installed_file(ctx, target):
    """Returns the one file a target installs."""
    info = target[DefaultInfo]
    if info.files_to_run.executable != None:
        return info.files_to_run.executable
    files = info.files.to_list()
    if len(files) != 1:
        fail("linux_package_deploy " + str(ctx.label) + ": " +
             str(target.label) + " provides " + str(len(files)) +
             " files, want exactly one")
    return files[0]

def _member_name(dst):
    """Returns the name of an install path in the import check, which allows no '='."""
    return dst.replace("=", "_")

def _linux_package_impl(ctx):
    """Runs nfpm once for one package format."""
    what = "linux_package_deploy " + str(ctx.label)
    contents = []
    inputs = []
    config = ctx.actions.declare_file(ctx.label.name + ".nfpm.yaml")
    stage = "%s/%s.stage" % (config.dirname, ctx.label.name)
    programs = [ctx.attr.binary] + [target for target in ctx.attr.extra_files if _is_program(target)]
    installs = [(_installed_file(ctx, ctx.attr.binary), ctx.attr.install_path, True)] + [
        (_installed_file(ctx, target), dst, _is_program(target))
        for target, dst in ctx.attr.extra_files.items()
    ]
    for info in shipped_runtimes(what, ctx.attr.runtime):
        beside = ctx.attr.install_path.rpartition("/")[0]
        installs.extend([(file, beside + "/" + file.basename, False) for file in info.files])
        installs.append((info.notice, "/usr/share/doc/" + ctx.attr.package + "/notices/" + info.name, False))
    for file, dst, program in installs:
        dst_error = linux_package_dst_error(dst)
        if dst_error != "":
            fail(dst_error + " (in " + str(ctx.label) + ")")
        contents_src = stage + "/" + str(len(inputs))
        inputs.append(file)
        contents.append({
            "dst": dst,
            "file_info": {"mode": 493 if program else 420, "mtime": _MTIME},
            "src": contents_src,
            "type": "file",
        })
    for target in programs:
        check_program_runfiles(what, target, inputs, "extra_files")

    id = platform_identity(ctx)
    arch_error = linux_package_arch_error(id.os, id.cpu)
    if arch_error != "":
        fail(arch_error + " (in " + str(ctx.label) + ")")
    arch = arch_name(id.cpu, "amd64")

    ctx.actions.write(
        output = config,
        content = linux_package_config(
            ctx.attr.package,
            ctx.attr.version,
            arch,
            ctx.attr.maintainer,
            ctx.attr.description,
            contents,
        ) + "\n",
    )
    out = ctx.actions.declare_file(linux_package_filename(
        ctx.attr.package,
        ctx.attr.version,
        arch,
        ctx.attr.format,
    ))
    nfpm = ctx.executable._nfpm
    args = ctx.actions.args()
    args.add(stage)
    args.add_all(inputs)
    args.add("--")
    args.add(nfpm)
    args.add_all(["package", "--config", config, "--packager", ctx.attr.format, "--target", out])
    ctx.actions.run(
        executable = ctx.executable._nfpm_stage,
        arguments = [args],
        inputs = inputs + [config],
        tools = [nfpm],
        outputs = [out],
        env = {"SOURCE_DATE_EPOCH": "315532800"},
        mnemonic = "NfpmPackage",
        progress_message = "Building " + out.basename,
    )
    return [
        DefaultInfo(files = depset([out])),
        OutputGroupInfo(**check_program_imports(
            ctx,
            {_member_name(dst): file for file, dst, _ in installs},
            provided_libraries(ctx.attr.runtime),
        )),
    ]

linux_package = rule(
    doc = "Builds one deb, rpm or apk package from files with nfpm.",
    implementation = _linux_package_impl,
    cfg = platforms_transition(single = "linux_package_deploy"),
    attrs = {
        "binary": attr.label(allow_files = True, aspects = [program_aspect], mandatory = True, doc = "Program to install."),
        "description": attr.string(mandatory = True, doc = "Package description."),
        "extra_files": attr.label_keyed_string_dict(
            allow_files = True,
            aspects = [program_aspect],
            doc = "More files to install, mapped to their absolute install path.",
        ),
        "format": attr.string(mandatory = True, values = LINUX_PACKAGE_FORMATS, doc = "Package format."),
        "install_path": attr.string(mandatory = True, doc = "Absolute install path of binary."),
        "maintainer": attr.string(mandatory = True, doc = "Maintainer, as 'Name <email>'."),
        "package": attr.string(mandatory = True, doc = "Package name."),
        "version": attr.string(mandatory = True, doc = "Package version."),
        "_nfpm": attr.label(
            default = Label("//deploy/private/tools:nfpm"),
            cfg = "exec",
            executable = True,
            allow_single_file = True,
        ),
        "_nfpm_stage": attr.label(
            default = Label("//deploy/private:nfpm_stage"),
            executable = True,
            cfg = "exec",
        ),
    } | IMPORTS_ATTRS | single_platform_attrs("linux_package_deploy"),
)

def linux_package_deploy(
        name,
        binary,
        version,
        package = "",
        formats = ["deb", "rpm"],
        platforms = [],
        maintainer = "unknown <unknown@example.com>",
        description = "",
        install_path = None,
        extra_files = {},
        release_tag = "",
        tag_from_head = False,
        notes = "commits",
        notes_file = None,
        build_mode = "release",
        sbom = None,
        size_budget = None,
        tags = None,
        visibility = None,
        testonly = False,
        target_compatible_with = None,
        runtime = []):
    """Builds Linux packages from one binary and publishes them as a draft GitHub release."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    where = " (in " + native.package_name() + ":" + name + ")"
    version_error = linux_package_version_error(version)
    if version_error != "":
        fail(version_error + where)
    pkg, version = deploy_identity(name, package, version, linux_package_name_error, linux_package_version_error)
    formats_error = linux_package_formats_error(formats)
    if formats_error != "":
        fail(formats_error + where)

    artifacts = []
    for fmt in formats:
        target = name + "_" + fmt
        linux_package(
            name = target,
            platforms = [str(label) for label in platform_labels(platforms)],
            binary = binary,
            description = description or pkg,
            extra_files = extra_files,
            format = fmt,
            install_path = install_path or "/usr/bin/" + pkg,
            maintainer = maintainer,
            package = pkg,
            runtime = runtime,
            version = version,
            **attrs,
        )
        artifacts.append(":" + target)

    github_deploy(
        name = name,
        artifacts = artifacts,
        release_tag = release_tag,
        tag_from_head = tag_from_head,
        notes = notes,
        notes_file = notes_file,
        build_mode = build_mode,
        sbom = sbom,
        size_budget = size_budget,
        **attrs,
    )
