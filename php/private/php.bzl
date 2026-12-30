"""Core PHP rules: php_library, php_binary and php_test on the pinned PHP and Composer."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:rlocation.bzl", "external_path", "runfiles_path")
load("//php/private/toolchain:php.bzl", "EXEC_TOOLCHAIN_TYPE", "TOOLCHAIN_TYPE")
load(":providers.bzl", "PhpInfo", "PhpTestInfo")

visibility("public")

PHP_SOURCE_EXTS = [".php"]

_TOOL = Label("//php/private:tool.php")

_DECLARATIONS = Label("//php/private:declarations.php")

_SHARED_AUTOLOAD = Label("//php/private:shared_autoload.php")

_COMPOSER = Label("@php_composer//:composer.phar")

_FUZZ_DRIVER = Label("//php/private:fuzz_driver.php")

_FUZZ_LIBRARIES = [
    (Label("@dx_php_fuzzer//:src/Fuzzer.php"), Label("@dx_php_fuzzer//:files")),
    (Label("@dx_php_fuzzer_parser//:lib/PhpParser/Node.php"), Label("@dx_php_fuzzer_parser//:files")),
    (Label("@dx_php_fuzzer_interceptor//:src/Interceptor.php"), Label("@dx_php_fuzzer_interceptor//:files")),
    (Label("@dx_php_fuzzer_getopt//:src/GetOpt.php"), Label("@dx_php_fuzzer_getopt//:files")),
]

_PHPUNIT = Label("@php_phpunit//:phpunit.phar")
_PHPUNIT_PACKAGE = "phpunit/phpunit"
_PHPUNIT_RUNNER = Label("//php/private:phpunit_runner.php")
_UNREAD_ANNOTATIONS = Label("//php/private:UnreadAnnotations.php")
_PHPUNIT_FLAGS = [
    "--fail-on-empty-test-suite",
    "--fail-on-deprecation",
    "--fail-on-notice",
    "--fail-on-phpunit-warning",
    "--fail-on-risky",
    "--fail-on-warning",
    "--disallow-test-output",
    "--do-not-cache-test-index",
    "--do-not-record-test-run-history",
]

def autoloader_suffix(label):
    """Returns the Composer autoloader suffix for one label: letters, digits and underscores only."""
    text = (label.repo_name or "main") + "_" + label.package + "_" + label.name
    out = ["Dx_"]
    for c in text.elems():
        out.append(c if c.isalnum() else "_")
    return "".join(out)

def ini_flags(ini):
    """Returns the -d flags for an ini dict, sorted by key."""
    return [flag for key in sorted(ini.keys()) for flag in ("-d", key + "=" + ini[key])]

def ini_lines(ini):
    """Returns the descriptor lines of an ini dict, sorted by key."""
    return [descriptor_line(lit(flag)) for flag in ini_flags(ini)]

def _src_args(file):
    return ["--src", file.path, external_path(file.short_path)]

def _data_args(file):
    return ["--data", file.path, external_path(file.short_path)]

def _package_args(package):
    return ["--package", package.manifest.path, package.root]

def _file_args(file):
    return ["--file", external_path(file.short_path)]

def _staged_data(ctx):
    """Returns the data files of one target that lie beside its sources: those of its own repository, without the programs, which need their runfiles."""
    return [
        file
        for target in getattr(ctx.attr, "data", [])
        if not target[DefaultInfo].files_to_run.runfiles_manifest
        for file in target[DefaultInfo].files.to_list()
        if file.owner.repo_name == ctx.label.repo_name
    ]

def _declarations(ctx, files):
    """Returns the files that PHPStan reads for dependents: each PHP source without its function bodies, so that a body edit reruns no dependent."""
    if not files:
        return []
    php = ctx.toolchains[EXEC_TOOLCHAIN_TYPE].php
    outputs = []
    args = ctx.actions.args()
    for file in files:
        if file.is_directory:
            outputs.append(file)
            continue
        out = ctx.actions.declare_file(ctx.label.name + ".decls/" + external_path(file.short_path))
        args.add_all([file, out])
        outputs.append(out)
    made = [out for out in outputs if not out.is_directory]
    if made:
        args.use_param_file("@%s", use_always = True)
        args.set_param_file_format("multiline")
        ctx.actions.run(
            executable = php.interpreter,
            arguments = ["-n", ctx.file._declarations.path, args],
            inputs = [file for file in files if not file.is_directory] + [ctx.file._declarations],
            outputs = made,
            mnemonic = "PhpDeclarations",
            progress_message = "Stripping function bodies of %{label}",
            toolchain = EXEC_TOOLCHAIN_TYPE,
        )
    return outputs

def _php_info(ctx, srcs, data = [], declare = True):
    deps = [dep[PhpInfo] for dep in ctx.attr.deps]
    cycle = getattr(ctx.files, "cycle_srcs", [])
    typecheck_deps = depset(
        _declarations(ctx, [f for f in cycle if f not in srcs]) if declare else [],
        transitive = [info.declarations for info in deps],
    )
    return PhpInfo(
        autoload_files = depset(
            getattr(ctx.files, "autoload_files", []),
            transitive = [info.autoload_files for info in deps],
        ),
        package_files = depset(transitive = [info.package_files for info in deps]),
        packages = depset(transitive = [info.packages for info in deps]),
        transitive_data = depset(_staged_data(ctx) + data, transitive = [info.transitive_data for info in deps]),
        transitive_srcs = depset(srcs + cycle, transitive = [info.transitive_srcs for info in deps]),
        typecheck_srcs = depset(srcs),
        typecheck_deps = typecheck_deps,
        declarations = depset(_declarations(ctx, srcs) if declare else [], transitive = [typecheck_deps]),
    )

def _lint(ctx, srcs):
    if not srcs:
        return []
    php = ctx.toolchains[EXEC_TOOLCHAIN_TYPE].php
    marker = ctx.actions.declare_file(ctx.label.name + ".lint.ok")
    args = ctx.actions.args()
    args.add(marker)
    args.add_all(srcs)
    args.use_param_file("@%s")
    args.set_param_file_format("multiline")
    ctx.actions.run(
        executable = php.interpreter,
        arguments = ["-n", ctx.file._tool.path, "lint", args],
        inputs = srcs + [ctx.file._tool],
        outputs = [marker],
        mnemonic = "PhpLint",
        progress_message = "Linting the PHP sources of %{label}",
        toolchain = EXEC_TOOLCHAIN_TYPE,
    )
    return [marker]

_COMPOSER_FILES = [
    "ClassLoader.php",
    "InstalledVersions.php",
    "LICENSE",
    "autoload_classmap.php",
    "autoload_files.php",
    "autoload_namespaces.php",
    "autoload_psr4.php",
    "autoload_real.php",
    "autoload_static.php",
    "include_paths.php",
    "installed.json",
    "installed.php",
]

_RUNTIME = "vendor/autoload_runtime.php"

def stage_root(path):
    """Returns the one output below the autoload root that holds a staged source: its top folder, or a deeper one under `vendor`, which the package links share."""
    parts = path.split("/")
    return "/".join(parts[:3]) if parts[0] == "vendor" else parts[0]

def staged_path_error(path, package_links, reserved):
    """Returns why no file can be staged at a path, or None: it lies in the folder of a linked Composer package, or it is one of the reserved autoloader files."""
    key = stage_root(path)
    if key in package_links:
        return "the file %s lies in the folder of the Composer package %s" % (path, key.removeprefix("vendor/"))
    if path in reserved:
        return "the data file %s has the path of a file of the generated autoloader; leave the local vendor folder out of data" % path
    return None

def stage_folder(name, paths):
    """Returns the autoload root of a target, which names the set of outputs that it holds."""

    # Why: PHP runs the real files, and Bazel leaves the outputs of an earlier build beside them, where `__DIR__` finds a file that is no longer declared.
    return "_%x/%s.php" % (hash("\n".join(sorted(paths))) & 0xffffffff, name)

def _autoload(ctx, info, suffix, test = False, bootstrap = None):
    """Stages every source and data file under <name>.php/ in a folder of its own set of files, links the shared package copies into its vendor folder and runs an offline composer dump-autoload."""
    php = ctx.toolchains[EXEC_TOOLCHAIN_TYPE].php
    links = {
        "vendor/" + package.name: package
        for package in info.packages.to_list()
        if package.tree
    }
    outputs = {
        "composer.json": ctx.actions.declare_file,
        "vendor/autoload.php": ctx.actions.declare_file,
    }

    # Why: a folder would hold the links to packages of the vendor `composer`, such as composer/semver.
    for name in _COMPOSER_FILES:
        outputs["vendor/composer/" + name] = ctx.actions.declare_file
    if test:
        outputs["vendor/bootstrap.php"] = ctx.actions.declare_file
    runtime = "vendor/symfony/runtime" in links
    prepend = "vendor/autoload.php"
    if runtime:
        prepend = "vendor/autoload_prepend.php"
        for path in [prepend, _RUNTIME]:
            outputs[path] = ctx.actions.declare_file
    reserved = [path for path in outputs if path not in ["composer.json", _RUNTIME]]
    srcs = info.transitive_srcs.to_list() + ([bootstrap] if bootstrap else [])
    for files, taken in [(srcs, []), (info.transitive_data.to_list(), reserved)]:
        for file in files:
            path = external_path(file.short_path)
            error = staged_path_error(path, links, taken)
            if error:
                fail("%s: %s" % (ctx.label, error))
            key = stage_root(path)
            if key not in outputs:
                outputs[key] = ctx.actions.declare_file if key == path and not file.is_directory else ctx.actions.declare_directory
    root = stage_folder(ctx.label.name, outputs.keys() + links.keys())
    staged = {path: declare(root + "/" + path) for path, declare in outputs.items()}
    autoload = staged["vendor/autoload.php"]
    args = ctx.actions.args()
    args.add_all([ctx.file._composer, autoload.dirname.removesuffix("/vendor"), suffix])
    args.add_all(info.transitive_srcs, map_each = _src_args)
    args.add_all(info.transitive_data, map_each = _data_args)
    args.add_all(info.autoload_files, map_each = _file_args)
    args.add_all(info.packages, map_each = _package_args)
    args.add_all(info.package_files, before_each = "--package-file")
    if test:
        args.add("--test")
    if bootstrap:
        args.add_all(["--bootstrap", bootstrap.path, external_path(bootstrap.short_path)])
    args.use_param_file("@%s")
    args.set_param_file_format("multiline")
    ctx.actions.run(
        executable = php.interpreter,
        arguments = ["-n", ctx.file._tool.path, "autoload", args],
        inputs = depset(
            [ctx.file._tool, ctx.file._composer] +
            ([bootstrap] if bootstrap else []) +
            [package.extensions for package in info.packages.to_list() if package.extensions],
            transitive = [info.transitive_srcs, info.transitive_data, info.package_files],
        ),
        outputs = staged.values(),
        mnemonic = "PhpAutoload",
        progress_message = "Writing the Composer autoloader of %{label}",
        toolchain = EXEC_TOOLCHAIN_TYPE,
    )
    linked = []
    for path, package in links.items():
        link = ctx.actions.declare_directory(root + "/" + path)
        ctx.actions.symlink(output = link, target_file = package.tree)
        linked.append(link)
    program_root = runfiles_path(ctx.workspace_name, autoload.short_path).removesuffix("/vendor/autoload.php")
    return struct(
        files = depset(staged.values() + linked),
        prepend = program_root + "/" + prepend,
        # Why: PHP resolves the links, so a package looks for ../../autoload.php beside its shared copy.
        run_files = depset(staged.values() + linked + [package.autoload for package in links.values()]),
        root = program_root,
    )

def lit(text):
    """Returns a launcher token for one literal argument."""
    return ("arg", text)

def rf(key):
    """Returns a launcher token for the absolute path of one runfiles key."""
    return ("path", key)

def rf_prefixed(prefix, key):
    """Returns a launcher token for a prefix followed by the absolute path of one runfiles key."""
    return ("prefixed", prefix, key)

def env_flag(flag, var):
    """Returns a launcher token for a flag and the value of an environment variable, left out when the variable is unset or empty."""
    return ("env_flag", flag, var)

def descriptor_line(token):
    """Returns the descriptor line of one launcher token."""
    kind = token[0]
    for text in token[1:]:
        if "\n" in text or "\r" in text or (kind in ("prefixed", "env_flag") and "\t" in text):
            fail("launcher token " + repr(token) + " cannot hold a line break or tab")
    if kind in ("prefixed", "env_flag"):
        return kind + "=" + token[1] + "\t" + token[2]
    return kind + "=" + token[1]

def launcher_descriptor(php, ini, tokens):
    """Returns the descriptor text the native launcher reads: the runfiles php with -n, the ini flags and the tokens."""
    lines = ["program=" + php, "arg=-n"] + ini_lines(ini)
    lines.extend([descriptor_line(token) for token in tokens])
    return "\n".join(lines) + "\n"

def write_launcher(ctx, php, ini, tokens):
    """Writes the native launcher of a php program with its descriptor."""
    key = runfiles_path(ctx.workspace_name, php.interpreter.short_path)
    launcher, _, runfiles = write_native_launcher(ctx, launcher_descriptor(key, ini, tokens))
    return launcher, runfiles

def _write_launcher(ctx, tokens):
    """Writes the launcher of a binary or test."""
    php = ctx.toolchains[TOOLCHAIN_TYPE].php
    launcher, runfiles = write_launcher(ctx, php, ctx.attr.ini, tokens)
    return launcher, runfiles.merge(ctx.runfiles(transitive_files = php.files))

def _runfiles(ctx, files, transitive, base = None):
    runfiles = ctx.runfiles(files = files + ctx.files.data, transitive_files = depset(transitive = transitive))
    return runfiles.merge_all(
        ([base] if base else []) +
        [target[DefaultInfo].default_runfiles for target in ctx.attr.data + ctx.attr.deps],
    )

def _instrumented(ctx, source_attributes = None):
    return coverage_common.instrumented_files_info(
        ctx,
        source_attributes = source_attributes or ["srcs"],
        dependency_attributes = ["deps", "data"],
        extensions = ["php"],
    )

def _php_library_impl(ctx):
    srcs = ctx.files.srcs + [f for f in ctx.files.autoload_files if f not in ctx.files.srcs]
    info = _php_info(ctx, srcs)
    return [
        info,
        DefaultInfo(files = depset(srcs), runfiles = _runfiles(ctx, srcs + ctx.files.cycle_srcs, [])),
        OutputGroupInfo(_validation = depset(_lint(ctx, srcs))),
        _instrumented(ctx),
    ]

def _program_srcs(ctx):
    srcs = list(ctx.files.srcs)
    for f in ctx.files.main:
        if f not in srcs:
            srcs.insert(0, f)
    return srcs

def _php_binary_impl(ctx):
    srcs = _program_srcs(ctx)
    info = _php_info(ctx, srcs)
    tree = _autoload(ctx, info, autoloader_suffix(ctx.label))
    root = tree.root
    tokens = [
        lit("-d"),
        rf_prefixed("auto_prepend_file=", tree.prepend),
        rf(root + "/" + external_path(ctx.file.main.short_path)),
    ]
    launcher, base = _write_launcher(ctx, tokens)
    return [
        info,
        DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = _runfiles(ctx, [], [tree.run_files], base)),
        OutputGroupInfo(_validation = depset(_lint(ctx, srcs)), php_autoload = tree.files),
        _instrumented(ctx, ["main", "srcs"]),
    ]

def _php_fuzz_binary_impl(ctx):
    srcs = _program_srcs(ctx)
    info = _php_info(ctx, srcs)
    tree = _autoload(ctx, info, autoloader_suffix(ctx.label))
    tokens = [
        lit("-d"),
        rf_prefixed("auto_prepend_file=", tree.prepend),
        rf(runfiles_path(ctx.workspace_name, ctx.file._driver.short_path)),
    ]
    tokens += [rf(runfiles_path(ctx.workspace_name, marker.short_path)) for marker in ctx.files._markers]
    tokens.append(rf(tree.root + "/" + external_path(ctx.file.main.short_path)))
    launcher, base = _write_launcher(ctx, tokens)
    extra = [ctx.file._driver] + ctx.files._markers + ctx.files._libraries
    return [
        info,
        DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = _runfiles(ctx, extra, [tree.run_files], base)),
        OutputGroupInfo(_validation = depset(_lint(ctx, srcs)), php_autoload = tree.files),
        _instrumented(ctx, ["main", "srcs"]),
    ]

def _php_test_impl(ctx):
    srcs = list(ctx.files.srcs)
    info = _php_info(ctx, srcs)

    # Why: PHPUnit resolves the paths of its configuration, `<source>` among them, from the folder of that file.
    staged = _php_info(ctx, srcs + [ctx.file._unread_annotations], ctx.files.config, declare = False)
    tree = _autoload(ctx, staged, autoloader_suffix(ctx.label), test = True, bootstrap = ctx.file.bootstrap)
    root = tree.root
    locked = any([package.name == _PHPUNIT_PACKAGE for package in info.packages.to_list()])
    phpunit = ctx.file._phpunit_runner if locked else ctx.file._phpunit
    tokens = [rf(runfiles_path(ctx.workspace_name, phpunit.short_path)), lit("--bootstrap"), rf(root + "/vendor/bootstrap.php")]
    if ctx.file.config:
        tokens += [lit("--configuration"), rf(root + "/" + external_path(ctx.file.config.short_path))]
    else:
        tokens.append(lit("--no-configuration"))
    tokens += [lit(flag) for flag in _PHPUNIT_FLAGS]
    tokens.append(env_flag("--log-junit", "XML_OUTPUT_FILE"))
    tokens.append(env_flag("--filter", "TESTBRIDGE_TEST_ONLY"))
    files = [rf(root + "/" + external_path(f.short_path)) for f in srcs]

    # Why: PHPUnit runs no test when its configuration asks for reports and no driver is loaded; only the coverage launcher loads one.
    launcher, base = _write_launcher(ctx, tokens + [lit("--no-coverage")] + files)
    return [
        info,
        PhpTestInfo(autoload = root + "/vendor/autoload.php", framework_phars = ([] if locked else [phpunit]) + ctx.files.framework_phars, ini = ctx.attr.ini, tokens = tokens + files),
        DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = _runfiles(ctx, [phpunit], [tree.run_files], base)),
        OutputGroupInfo(_validation = depset(_lint(ctx, srcs)), php_autoload = tree.files),
        _instrumented(ctx),
    ]

_COMMON_ATTRS = {
    "data": attr.label_list(allow_files = True, doc = "Files the code reads at run time. They lie beside the sources, so `__DIR__` finds them, and in runfiles."),
    "deps": attr.label_list(providers = [PhpInfo], doc = "php_library targets whose classes this target loads."),
    "_tool": attr.label(default = _TOOL, allow_single_file = True, cfg = "exec", doc = "The build-time helper script."),
    "_declarations": attr.label(default = _DECLARATIONS, allow_single_file = True, cfg = "exec", doc = "The script that writes the declaration copies."),
}

_RUN_ATTRS = _COMMON_ATTRS | NATIVE_LAUNCHER_ATTRS | {
    "ini": attr.string_dict(doc = "php.ini settings passed as -d flags; PHP otherwise runs with -n and no php.ini."),
    "_composer": attr.label(default = _COMPOSER, allow_single_file = True, cfg = "exec", doc = "The pinned Composer phar."),
}

php_library = rule(
    implementation = _php_library_impl,
    doc = "A set of PHP sources other PHP targets load through the Composer classmap autoloader.",
    attrs = _COMMON_ATTRS | {
        "autoload_files": attr.label_list(allow_files = PHP_SOURCE_EXTS, doc = "Sources required on every run, like Composer's `files` autoload."),
        "cycle_srcs": attr.label_list(allow_files = PHP_SOURCE_EXTS, doc = "Sources of libraries that need this one and that it names back, so loadable without a `deps` cycle."),
        "srcs": attr.label_list(allow_files = PHP_SOURCE_EXTS, doc = "PHP sources; every class in them joins the classmap."),
    },
    provides = [PhpInfo],
    toolchains = [EXEC_TOOLCHAIN_TYPE],
)

php_binary = rule(
    implementation = _php_binary_impl,
    doc = "Runs one PHP script on the pinned PHP with the classes of its deps autoloaded.",
    attrs = _RUN_ATTRS | {
        "main": attr.label(mandatory = True, allow_single_file = True, doc = "The script PHP runs."),
        "srcs": attr.label_list(allow_files = True, doc = "More PHP sources of this binary."),
    },
    executable = True,
    toolchains = [EXEC_TOOLCHAIN_TYPE, TOOLCHAIN_TYPE],
)

php_fuzz_binary = rule(
    implementation = _php_fuzz_binary_impl,
    doc = "Runs PHP-Fuzzer on the harness in main, with the libFuzzer flags that the fuzz runner passes.",
    attrs = _RUN_ATTRS | {
        "main": attr.label(mandatory = True, allow_single_file = True, doc = "The harness, which returns the closure to fuzz."),
        "srcs": attr.label_list(allow_files = True, doc = "More PHP sources of this harness."),
        "_driver": attr.label(default = _FUZZ_DRIVER, allow_single_file = True, doc = "The script that runs PHP-Fuzzer."),
        "_libraries": attr.label_list(default = [files for _, files in _FUZZ_LIBRARIES], allow_files = True, doc = "PHP-Fuzzer and its libraries."),
        "_markers": attr.label_list(default = [marker for marker, _ in _FUZZ_LIBRARIES], allow_files = True, doc = "One file of each library, which locates it."),
    },
    executable = True,
    toolchains = [EXEC_TOOLCHAIN_TYPE, TOOLCHAIN_TYPE],
)

php_test = rule(
    implementation = _php_test_impl,
    doc = "Runs PHPUnit test files on the pinned PHP, with the phpunit/phpunit of deps or else the pinned PHPUnit. An empty suite, a risky test, test output and any PHP deprecation, notice or warning fail it.",
    attrs = _RUN_ATTRS | {
        "bootstrap": attr.label(allow_single_file = PHP_SOURCE_EXTS, doc = "A script PHPUnit runs after the autoloader is set up and before the tests load, like `bootstrap` in phpunit.xml."),
        "config": attr.label(allow_single_file = [".xml", ".dist"], doc = "A phpunit.xml; without it PHPUnit runs with --no-configuration."),
        "framework_phars": attr.label_list(allow_files = [".phar"], doc = "More phars whose classes the checked files use, for the type check."),
        "srcs": attr.label_list(mandatory = True, allow_files = PHP_SOURCE_EXTS, doc = "PHPUnit test files PHPUnit runs."),
        "_phpunit": attr.label(default = _PHPUNIT, allow_single_file = True, doc = "The pinned PHPUnit phar."),
        "_phpunit_runner": attr.label(default = _PHPUNIT_RUNNER, allow_single_file = True, doc = "The script that runs the PHPUnit of deps."),
        "_unread_annotations": attr.label(default = _UNREAD_ANNOTATIONS, allow_single_file = True, doc = "The class that fails a test whose annotations PHPUnit does not read."),
    },
    test = True,
    toolchains = [EXEC_TOOLCHAIN_TYPE, TOOLCHAIN_TYPE],
)

def _php_autoload_tree_impl(ctx):
    info = _php_info(ctx, [])
    tree = _autoload(ctx, info, ctx.attr.suffix)
    return [DefaultInfo(files = tree.files, runfiles = ctx.runfiles(transitive_files = tree.run_files))]

php_autoload_tree = rule(
    implementation = _php_autoload_tree_impl,
    doc = "The staged autoload tree of some deps under a fixed autoloader suffix.",
    attrs = _COMMON_ATTRS | {
        "suffix": attr.string(mandatory = True, doc = "Composer autoloader suffix."),
        "_composer": attr.label(default = _COMPOSER, allow_single_file = True, cfg = "exec", doc = "The pinned Composer phar."),
    },
    toolchains = [EXEC_TOOLCHAIN_TYPE],
)

def _php_shared_autoload_impl(ctx):
    out = ctx.actions.declare_file("vendor/autoload.php")
    ctx.actions.expand_template(output = out, template = ctx.file._template, substitutions = {})
    return [DefaultInfo(files = depset([out]))]

php_shared_autoload = rule(
    implementation = _php_shared_autoload_impl,
    doc = "The `autoload.php` beside the shared package copies. It returns the autoloader of the program that runs.",
    attrs = {
        "_template": attr.label(default = _SHARED_AUTOLOAD, allow_single_file = True, doc = "The script."),
    },
)

def _php_package_tree_impl(ctx):
    php = ctx.toolchains[EXEC_TOOLCHAIN_TYPE].php
    tree = ctx.actions.declare_directory("vendor/" + ctx.attr.package)
    args = ctx.actions.args()
    args.add_all([tree], expand_directories = False)
    args.add("/".join([part for part in [ctx.label.repo_root, ctx.attr.files_root] if part]))
    args.add_all(ctx.files.srcs)
    args.use_param_file("@%s")
    args.set_param_file_format("multiline")
    ctx.actions.run(
        executable = php.interpreter,
        arguments = ["-n", ctx.file._tool.path, "package", args],
        inputs = ctx.files.srcs + [ctx.file._tool],
        outputs = [tree],
        mnemonic = "PhpPackage",
        progress_message = "Copying the Composer package %{label}",
        toolchain = EXEC_TOOLCHAIN_TYPE,
    )
    return [DefaultInfo(files = depset([tree]))]

php_package_tree = rule(
    implementation = _php_package_tree_impl,
    doc = "The one copy of a Composer package that every target links into its vendor folder.",
    attrs = {
        "files_root": attr.string(mandatory = True, doc = "The folder of this repository that holds the files."),
        "package": attr.string(mandatory = True, doc = "The Composer package name, vendor/name."),
        "srcs": attr.label_list(allow_files = True, doc = "Every file of the package."),
        "_tool": attr.label(default = _TOOL, allow_single_file = True, cfg = "exec", doc = "The build-time helper script."),
    },
    toolchains = [EXEC_TOOLCHAIN_TYPE],
)

def _php_loaded_extensions_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.run(
        executable = ctx.toolchains[EXEC_TOOLCHAIN_TYPE].php.interpreter,
        arguments = ["-n", ctx.file._tool.path, "loaded", out.path],
        inputs = [ctx.file._tool],
        outputs = [out],
        mnemonic = "PhpLoadedExtensions",
        progress_message = "Listing the PHP extensions for %{label}",
        toolchain = EXEC_TOOLCHAIN_TYPE,
    )
    return [DefaultInfo(files = depset([out]))]

php_loaded_extensions = rule(
    implementation = _php_loaded_extensions_impl,
    doc = "Lists the extensions that the pinned PHP of the execution platform loads, one per line.",
    attrs = {
        "_tool": attr.label(default = _TOOL, allow_single_file = True, cfg = "exec", doc = "The build-time helper script."),
    },
    toolchains = [EXEC_TOOLCHAIN_TYPE],
)

def _check_extensions(ctx):
    """Checks once per package, not in each program, that PHP has the extensions the package requires; returns the marker, or None when it requires none."""
    extensions = [
        name.removeprefix("ext-")
        for name in json.decode(ctx.attr.manifest_json).get("require") or {}
        if name.startswith("ext-")
    ]
    if not extensions:
        return None
    marker = ctx.actions.declare_file(ctx.label.name + ".extensions.ok")
    ctx.actions.run(
        executable = ctx.toolchains[EXEC_TOOLCHAIN_TYPE].php.interpreter,
        arguments = ["-n", ctx.file._tool.path, "extensions", marker.path, ctx.attr.package] + extensions,
        inputs = [ctx.file._tool],
        outputs = [marker],
        mnemonic = "PhpExtensions",
        progress_message = "Checking the PHP extensions of %{label}",
        toolchain = EXEC_TOOLCHAIN_TYPE,
    )
    return marker

def _php_composer_package_impl(ctx):
    deps = [dep[PhpInfo] for dep in ctx.attr.deps]
    manifest = ctx.actions.declare_file(ctx.label.name + ".installed.json")
    ctx.actions.write(manifest, ctx.attr.manifest_json + "\n")
    package = struct(
        name = ctx.attr.package,
        version = ctx.attr.version,
        manifest = manifest,
        tree = ctx.file.tree if ctx.files.srcs else None,
        autoload = ctx.file.autoload,
        extensions = _check_extensions(ctx),
        root = "/".join([part for part in [ctx.label.repo_root, ctx.label.package, ctx.attr.files_root] if part]),
    )
    return [
        PhpInfo(
            autoload_files = depset(transitive = [info.autoload_files for info in deps]),
            package_files = depset(ctx.files.srcs + [manifest], transitive = [info.package_files for info in deps]),
            packages = depset([package], transitive = [info.packages for info in deps]),
            transitive_data = depset(transitive = [info.transitive_data for info in deps]),
            transitive_srcs = depset(transitive = [info.transitive_srcs for info in deps]),
            typecheck_deps = depset(transitive = [info.declarations for info in deps]),
            declarations = depset(transitive = [info.declarations for info in deps]),
        ),
        DefaultInfo(files = depset([manifest])),
    ]

php_composer_package = rule(
    implementation = _php_composer_package_impl,
    doc = "One Composer package fetched from the lock. Its files stay out of the classmap; Composer autoloads them from installed.json.",
    attrs = {
        "autoload": attr.label(mandatory = True, allow_single_file = True, doc = "The php_shared_autoload beside `tree`."),
        "deps": attr.label_list(providers = [PhpInfo], doc = "The packages this package requires."),
        "files_root": attr.string(doc = "The folder of this Bazel package that holds the files."),
        "manifest_json": attr.string(mandatory = True, doc = "The lock entry staged into vendor/composer/installed.json, as JSON."),
        "package": attr.string(mandatory = True, doc = "The Composer package name, vendor/name."),
        "srcs": attr.label_list(allow_files = True, doc = "Every file of the package."),
        "tree": attr.label(mandatory = True, allow_single_file = True, doc = "The php_package_tree of the package."),
        "version": attr.string(mandatory = True, doc = "The locked package version."),
        "_tool": attr.label(default = _TOOL, allow_single_file = True, cfg = "exec", doc = "The build-time helper script."),
    },
    provides = [PhpInfo],
    toolchains = [EXEC_TOOLCHAIN_TYPE],
)

def _php_composer_cycle_impl(ctx):
    return [
        _php_info(ctx, []),
        DefaultInfo(files = depset(transitive = [dep[DefaultInfo].files for dep in ctx.attr.deps])),
    ]

php_composer_cycle = rule(
    implementation = _php_composer_cycle_impl,
    doc = "A Composer package that needs itself through its requirements. It brings every package of that circle, as Bazel allows no circle between targets.",
    attrs = {
        "deps": attr.label_list(mandatory = True, providers = [PhpInfo], doc = "The php_composer_package of every package in the circle."),
    },
    provides = [PhpInfo],
)
