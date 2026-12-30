"""Providers PHP rules expose to dx tooling."""

visibility(["//php/private/quality", "//php/tests", "//tools/docs/php"])

def _php_info_init(*, transitive_data = depset(), typecheck_srcs = depset(), typecheck_deps = depset(), declarations = depset(), **kwargs):
    return dict(
        kwargs,
        transitive_data = transitive_data,
        typecheck_srcs = typecheck_srcs,
        typecheck_deps = typecheck_deps,
        declarations = declarations,
    )

PhpInfo = provider(
    doc = "PHP sources a target makes loadable, staged by external_path() below one autoload root.",
    init = _php_info_init,
    fields = {
        "autoload_files": "Depset of sources Composer requires on every run (its `files` autoload).",
        "package_files": "Depset of every file of the Composer packages of the target and its deps, manifests included.",
        "packages": "Depset of Composer package structs: name, version, manifest (File), root (exec path of the package root), tree (the shared copy, None for a package without files), autoload (the autoload.php beside that copy) and extensions (the marker that PHP has the extensions it requires, None when it requires none).",
        "transitive_data": "Depset of every data file staged beside the sources of the target and its deps.",
        "declarations": "Depset of the files that PHPStan reads when a target depends on this one: every PHP source of the target and its deps without its function bodies.",
        "transitive_srcs": "Depset of every PHP source of the target and its deps.",
        "typecheck_deps": "Depset of the declaration files that PHPStan reads when it checks this target.",
        "typecheck_srcs": "Depset of the sources of this target, which PHPStan reads whole.",
    },
)[0]

PhpTestInfo = provider(
    doc = "What a php_test runs, so a wrapper can write its own launcher.",
    fields = {
        "autoload": "Runfiles path of the vendor/autoload.php of the test.",
        "framework_phars": "The phars with the classes the test files use: the pinned PHPUnit when deps hold none and, for a benchmark, phpbench.",
        "ini": "The php.ini settings of the test, as a dict.",
        "tokens": "Launcher tokens after the php flags: PHPUnit, its flags and the test files.",
    },
)
