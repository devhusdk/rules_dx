# PHP

This directory helps you build, run and test PHP code with rules_dx.
The [PHP page](https://devhusdk.github.io/rules_dx/docs/languages/php.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Autoloading

Each `php_binary` and `php_test` runs one build action on the pinned PHP:

1. It copies the sources and the `data` files of the target and all its
   `deps` into `<name>.php/`, in a folder of its own for each set of files.
2. It runs `composer dump-autoload --classmap-authoritative` offline, with
   no network, no git and an empty home directory.
3. The binary loads the result with `auto_prepend_file`. The test loads it
   with PHPUnit's `--bootstrap`, before a `bootstrap` script of your own.

The class map lists only classes from the target and its `deps`. A class
from a library that is not in `deps` fails with `Class "..." not found`. You
do not need a PSR-4 layout.

`Composer\InstalledVersions` lists the Composer packages the target depends on,
directly or through its `deps`. Its root package is `dx/autoload` `0.0.0`.

### Runfiles

PHP code finds a [file in `data`](#files-that-are-not-php) through `__DIR__`. A
program in `data`, or a file of another repository, is only in the runfiles:
the files Bazel places beside a program when it runs. Put
`@rules_dx//php:runfiles` in `deps` and look it up by its runfiles path:

```php
use Bazel\Runfiles\Runfiles;

$path = Runfiles::create()->rlocation('_main/app/data.txt');
```

- `rlocation` works with a runfiles directory and with a manifest only
  (`RUNFILES_MANIFEST_ONLY=1`).
- It returns `null` when the manifest does not list the path.
- An apparent repository name, like `my_dep/file.txt`, maps through the repo
  mapping.
- `envVars()` returns the environment a child Bazel program needs to find
  the same runfiles.

### Composer packages

List your requirements in `composer.json`. Then:

1. Run `dx generate --apply`. It resolves the requirements from the Packagist
   API and writes `composer.lock.json` and the `composer.lock` that Composer
   reads beside `composer.json`. When you already have a `composer.lock`, its
   versions stay where they still fit. For a `composer.json` at the root it
   also adds the `@composer` hub to `MODULE.bazel`. A hub is one Bazel
   repository that holds a target for every locked package.
2. Put a package in the `deps` of a `php_library`, `php_binary` or
   `php_test` as `@composer//<vendor>/<name>`, for example
   `@composer//psr/http-factory`.

To add another package and refresh the lock:

```sh
dx add --apply composer:monolog/monolog
```

Bazel fetches every package through its repository cache. Composer never
runs at fetch time, and package scripts never run.

How packages load:

- A package's `require`, `replace` and `provide` entries become its deps. A
  requirement that matches no package in the lock fails the build.
- A program does not build when one of its packages requires a PHP extension
  that the pinned PHP does not have. The error names the package once, also
  when many programs need it. Remove the package from `composer.json`, or keep it
  out of `deps`: add `# gazelle:dx_ignore_import php <import>` to the
  `BUILD.bazel` file and run `dx generate --apply`. `dx generate --apply`
  warns about such a package when it writes the lock. It checks the PHP of the
  machine that runs it.
- Bazel builds each package once. A target links the packages it needs under
  `vendor/<name>/` and writes their lock entries into
  `vendor/composer/installed.json`. The same `composer dump-autoload` then
  builds the PSR-4, PSR-0, classmap and `files` autoload.
- PHP resolves these links, so `__DIR__` inside a package names the shared copy.
  The other packages of the lock lie beside it, but your project does not lie
  above it. `vendor/autoload.php` there returns the autoloader of the running
  program.
- Images and other archives of the runfiles hold real files. To build a phar
  from `bazel-bin`, copy the folder with `cp -RL` first.
- A class whose package is not in `deps` fails with `Class "..." not found`.
- A `composer-plugin` package, such as `php-http/discovery`, is a plain library.
  Its classes load, but its plugin never runs, so nothing it would generate or
  install is there. `symfony/runtime` is the exception: see [Symfony](#symfony).
- Package files are not linted.

How the lock picks versions:

- It keeps a package's locked version while its requirements allow it.
  Otherwise it starts with the newest stable release they allow. A release
  whose `php` requirement or conflict excludes the pinned PHP is never picked,
  and a new pinned PHP makes the lock stale.
- A package in both `require` and `require-dev` must satisfy both constraints.
- When these releases do not fit together, it tries older ones, always in the
  same order. If it finds no set that fits, locking fails and names the first
  conflict.
- One lock tries at most 1,000 sets. If the search stops there, locking fails
  and says so, also when it already found a set that fits.
- It meets a requirement through `replace` or `provide` only with packages that
  the set already needs. It does not try older releases to find another package
  that offers a missing name. Require that package in `composer.json`.
- Only stable releases lock. As in Composer, a patch release such as `2.4.6-p1`
  is stable and newer than `2.4.6`; alpha, beta and RC releases are not stable.
  In a package's requirement it ignores flags such as `@dev` and every branch
  (`dev-main`, `8.0.x-dev`), and passes over a release that requires only
  branches. A range that names a branch is not a branch: `^8.0.x-dev` allows 8.1
  and later 8.x releases, as in Composer.
- It does not lock a `composer-plugin` release without code to autoload, a
  release with a requirement or conflict it cannot read, such as `^two`, or a
  release whose `replace` or `provide` it cannot read when the set needs that
  entry. It locks another set only when that set is not just an older one.
  Otherwise it fails, and names the cause and the older versions to require in
  `composer.json`.
- It never locks a package together with a release that its `conflict` entry
  names, or with a package that replaces such a release. The `conflict` entries
  of `composer.json` count too. It ignores a conflict with a name that packages
  only `provide`.
- It does not check requirements on or conflicts with `ext-*`. The build checks
  the requirements.
- `dx update <set>:<package>` resolves that one package again.
- It records each package's archive sha256 and PSR-4 namespaces. When packages
  share a namespace, it lists the classes of each one instead, so an import
  resolves to the right package.
- It reuses unchanged packages without downloading them. It downloads a package
  again when another one starts to share its namespace.

The lock refuses:

- branches in `composer.json`, a requirement there that asks for less stable
  releases (`@dev`, `@alpha`, `@beta`, `@RC`, `^8.0.x-dev` or `^2.0-beta1`), and
  a `minimum-stability` other than `stable`;
- `composer-plugin` packages without a `psr-4`, `psr-0`, `classmap` or `files`
  autoload entry: they only hold a plugin, and plugins never run;
- packages that are not on Packagist. It does not read `repositories` in
  `composer.json`. When Packagist has a package with the same name, it locks that
  one;
- packages without a zip dist (source-only);
- a `php` requirement in `composer.json` that excludes the pinned PHP.

## Tests

### Choose the PHPUnit version

Add `phpunit/phpunit` to `composer.json` and lock it. `php_test` then runs that
version:

```python
php_test(
    name = "app_test",
    srcs = ["tests/AppTest.php"],
    deps = [":app", "@composer//phpunit/phpunit"],
)
```

`dx generate` adds this dep for you. When no lock has PHPUnit, or `deps` does
not list it, the test runs the PHPUnit that rules_dx pins. When two locks in
scope have it and neither is your main `composer` lock, add the dep yourself.

You need PHPUnit 9.6 or newer. Within major versions 10, 11 and 12, you need
10.5, 11.5 and 12.5.

Your `phpunit.xml` must have a schema that your PHPUnit version reads. Run
`phpunit --migrate-configuration` to update an old file.

### What fails a test

`php_test` runs PHPUnit with every PHP error level reported. Besides a failed
assertion, these fail the test:

- a PHP deprecation, notice or warning, also one from a dependency;
- a risky test, such as one without assertions;
- output the test does not expect;
- an empty suite.

With PHPUnit 9, 10 or 11, a deprecation, notice or warning raised outside a
test, such as while a file loads or in a data provider, is printed and does not
fail the test. With PHPUnit 9, a `--test_filter` that matches nothing passes.

The `failOn` settings of a `config` file do not change this. Its `beStrictAbout`
settings do count. To allow tests without assertions, set
`beStrictAboutTestsThatDoNotTestAnything="false"` in your `phpunit.xml`.
`dx generate` names that file as `config`:

```python
php_test(
    name = "app_test",
    srcs = ["tests/AppTest.php"],
    config = "phpunit.xml",
    deps = [":app"],
)
```

`dx generate` keeps a `config` you set that names another file.

PHPUnit 12 and newer, the pinned one included, do not read annotations in
comments, such as `@dataProvider`, `@depends` or `@test`. A test that gets its
arguments from an annotation fails with `Too few arguments`. `php_test` also fails, and names the
method and the attribute to add, when only an annotation says that:

- a method is a test (`@test`);
- a method runs around the tests (`@before`, `@after`, `@beforeClass`,
  `@afterClass`, `@preCondition` or `@postCondition`);
- a test whose arguments are all optional has data sets (`@dataProvider` or
  `@testWith`).

Methods from Composer packages are not checked. Other annotations, such as
`@group`, have no effect, and nothing reports them.

Use the attributes in `PHPUnit\Framework\Attributes` instead. You can keep the
annotation for an older PHPUnit that you run yourself:

```php
/**
 * @dataProvider sums
 */
#[DataProvider('sums')]
public function testSum(int $a, int $b, int $sum): void
```

Set `bootstrap` to a script that must run before the tests load, for example one
that replaces a function such as `header()`:

```python
php_test(
    name = "app_test",
    srcs = ["tests/AppTest.php"],
    bootstrap = "tests/bootstrap.php",
    deps = [":app"],
)
```

The autoloader is ready when the script starts. The script can also load it
itself, with `require __DIR__ . "/../vendor/autoload.php"`.

A test runs on a read-only copy of its sources and `data`. Write files under
`sys_get_temp_dir()`, not under `__DIR__`.

A test that expects a deprecation with `expectUserDeprecationMessage()` also
needs PHPUnit's `#[IgnoreDeprecations]` attribute. The test still fails when the
deprecation is missing.

## Generate

`dx generate` writes `php_library`, `php_test` and `php_binary` rules.

- Each package takes its own `.php` files plus every `.php` under `src/`
  that has no `BUILD` file of its own. One library holds a whole tree, so
  namespaces that refer to each other do not form dependency cycles.
- Files that only configure a tool get no target: `.php-cs-fixer.php`,
  `.php-cs-fixer.dist.php`, `.phpstorm.meta.php`, `ecs.php`,
  `monorepo-builder.php`, `phpstan-baseline.php`, `rector.php`,
  `rector.dist.php`, `scoper.inc.php` and `*.neon.php`. The same names below
  `src/`, `tests/` or `test/` are code. To lint and format one, list it in a
  `php_library` of your own, which `dx generate` keeps.
- Any other folder gets its own library. When folders under a directory that
  `autoload` or `autoload-dev` in `composer.json` names use each other in a
  circle, that directory gets one library with all their files, and a test in
  a subfolder is named after its folder too, such as `item_price_test`. A
  subfolder with its own `BUILD` file keeps its own targets.
- Each `*Test.php` outside `src/` gets one `php_test`:
  `GreeterTest.php` becomes `greeter_test`. The file must declare a class
  that is not abstract and extends another class. A `*Test.php` without one
  is library code, unless a `php_test` already lists it. Under `src/` a
  `*Test.php` is always library code.
- All other `.php` files under `tests/` and `test/` go to one `testonly`
  library, `<package>_test_support`. A file that a hand-written `php_test`
  lists stays there. A test class that another test uses, such as one it
  extends, is in this library and keeps its own `php_test`.
- Files that `autoload-dev.files` in the nearest `composer.json` names go to
  the `autoload_files` of that library, after the files you listed there. In
  a test directory with its own `BUILD` file they go to the library of that
  package. An entry whose file no longer exists is removed. Composer loads
  these files in every test, so each `php_test` depends on the library that
  has them.
- When the nearest `phpunit.xml`, `phpunit.dist.xml` or `phpunit.xml.dist`
  names a `bootstrap` script, each `php_test` gets it as `bootstrap`, and the
  library that lists the script as a dep. Without such a file, a `bootstrap`
  you set yourself stays.
- Each `php_test` gets the nearest of those files as `config`. A test in another
  package uses it through the `phpunit_config` filegroup next to the file. A
  `config` you set yourself stays.
- A new library in another directory that `autoload-dev` names is also
  `testonly`.
- When `autoload-dev.files` names a file outside a test directory and the
  package library uses a name from it, the new library is not `testonly`.

A class is found by what a file declares, not by its path, to match the
classmap autoload. The parser indexes every class, interface, trait and enum
declared at the top level of a file or namespace body, plus namespaced
functions and constants. References come from `use` clauses and from class
positions in the code: `extends`, `implements`, `new`, `X::`, `instanceof`,
`catch`, type declarations, attributes and `::class`. They resolve by PHP's
own rules: the current namespace and the `use` aliases.

- Classes, functions and constants that ship with PHP need no dep, and neither
  do `Composer\InstalledVersions`, `Composer\Autoload\ClassLoader` and
  `PHPUnit\` names, also in `src/`. When a target of yours has the name, or a
  Composer package other than PHPUnit, that one becomes a dep.
- A name that the file declares itself, such as a helper class in a test, needs
  no dep.
- A Composer package resolves through the lock. You need no directive. The lock
  lists the `psr-4` namespaces of each package and the classes in its
  `classmap`. When several packages declare the same class, the one with the
  class in a `psr-4` namespace gets it, and else the one Composer loads first.
  It also lists the functions that the `files` of the `autoload` entry declare,
  so `\trigger_deprecation()` finds `symfony/deprecation-contracts`. A function
  in a file that such a file includes is not listed: map it with
  `# gazelle:resolve php`.
- A string that is a full class name, such as `'Nyholm\Psr7\ServerRequest'`,
  adds the Composer package that has the class. A string that names no locked
  package, or a class of another target, adds nothing.
- Unqualified function and constant names are skipped. `require` and `include` are not read.
- A hand-set `autoload_files` stays out of `srcs`, and its declarations are
  indexed.

### Programs

`dx generate` writes a `php_binary` for each program:

- a `.php` file whose first line starts PHP, such as `#!/usr/bin/env php`;
- a file without an extension with that line, in a `bin`, `script` or
  `scripts` folder;
- a file that `bin` in the nearest `composer.json` names.

Files under `tests/` or `test/`, and `*Test.php` files, are never programs.

For `bin/area.php`, `dx generate` writes this in `bin/BUILD.bazel`:

```starlark
php_binary(
    name = "area_bin",
    srcs = ["area.php"],
    deps = ["//:geometry"],
)
```

Run it with `dx run bin`. `dx generate` keeps the `deps` of every
`php_binary` in step, including the ones you wrote yourself.

### Laravel

`dx generate` writes no program for `artisan`. Laravel also loads its config,
routes and views by path, so `dx generate` cannot see them. Add both to the root
`BUILD.bazel` by hand. `# keep` stops `dx generate` from removing a dependency:

```starlark
php_binary(
    name = "artisan_bin",
    main = "artisan",
    deps = [
        "//app/Models",  # keep
        "//bootstrap",  # keep
        "//config",  # keep
        "//database/migrations",  # keep
        "//public",  # keep
        "//resources/views",  # keep
        "//routes",  # keep
        "@composer//laravel/framework",
    ],
)
```

Give a feature test the same folders. `dx generate` sets its `config`.

The files of a program are read-only. Set `LARAVEL_STORAGE_PATH` to a folder
that Laravel can write. Set `APP_SERVICES_CACHE`, `APP_PACKAGES_CACHE`,
`APP_CONFIG_CACHE`, `APP_ROUTES_CACHE` and `APP_EVENTS_CACHE` to files in such a
folder. Set `APP_KEY` too, or list a `.env` file without secrets in `data`. For
SQLite, set `DB_DATABASE` to the full path of the database.

Then create the tables and start the web server:

```shell
dx run //:artisan_bin -- migrate
dx run //:artisan_bin -- serve
```

For tests, set these values in the `bootstrap` script of the `php_test`.

### Files that are not PHP

The files your code reads belong in `data`. They lie beside the PHP files, at the
same paths as in your project.

`dx generate` lists a file when the code names it with text after `__DIR__` or
`dirname(__DIR__)`, such as `__DIR__ . "/settings.txt"`. It leaves out a file
that Git ignores. For a file in a folder with its own `BUILD.bazel`, it lists the
target there that holds the file. When there is no such target, it prints a line
that names the file.

List the other files by hand, such as those with a variable in the path:

```starlark
php_library(
    name = "mail",
    srcs = ["src/Mail.php"],
    data = glob(["templates/**"]),
)
```

`src/Mail.php` reads `__DIR__ . "/../templates/$name.txt"`, in every program and
test that depends on `:mail`.

- List files with `glob`, not the name of a folder.
- `glob` skips a folder that has its own `BUILD.bazel`. `dx generate` writes one
  for YAML files. List its target too, such as `//config:yaml_files`.
- A `.php` file in `data` is copied, but its classes are not in the class map.
- Leave out `vendor/`, and files with secrets such as `.env.local`. Bazel can
  send files in `data` to a remote cache.
- Every program and test gets its own copy. Keep large files in the `data` of
  the few targets that read them.

### Symfony

Symfony reads its config, templates and translations by path, and loads bundles
that `dx generate` cannot see. Add them to the root `BUILD.bazel` by hand:

```starlark
php_library(
    name = "project",
    data = [
        ".env",
        ".env.test",
        "composer.json",
        "//config:yaml_files",
    ] + glob([
        "templates/**",
        "translations/**",
    ]),
    deps = [
        "//config",  # keep
        "@composer//symfony/browser-kit",  # keep
        "@composer//symfony/runtime",  # keep
        "@composer//symfony/twig-bundle",  # keep
        "@composer//symfony/yaml",  # keep
    ],
)
```

Add each package that `config/bundles.php` or a YAML file names to `deps`. Then
add `":project",  # keep` to the `deps` of each kernel test.

- The files of a program are read-only. Set `APP_CACHE_DIR`, `APP_BUILD_DIR`,
  `APP_SHARE_DIR` and `APP_LOG_DIR` to folders that Symfony can write.
- For a SQLite database, copy the file to `TEST_TMPDIR` in the `bootstrap` script
  of the test, and set `DATABASE_URL` to the copy.
- Files that a console command writes, such as `assets/vendor` and `var/sass`,
  must exist before the build. List them in `data`.

`bin/console` and `public/index.php` load `vendor/autoload_runtime.php`. Every
program and test with `@composer//symfony/runtime` in its `deps`, directly or
not, gets that file. It follows `extra.runtime` of a `composer.json` in `data`.
Your own `vendor/autoload_runtime.php` in `data` replaces it.

`dx generate` writes `console_bin` in `bin/BUILD.bazel`. Add `"//:project",  # keep`
to its `deps` and the folders above to its `env`, then run a command:

```shell
dx run //bin:console_bin -- about
```

To start a web server, write a script `bin/serve`:

```php
#!/usr/bin/env php
<?php

$public = escapeshellarg(dirname(__DIR__) . "/public");
passthru(escapeshellarg(PHP_BINARY) . " -n -S 127.0.0.1:8000 -t $public", $code);
exit($code);
```

Run `dx generate --apply`. Give `serve_bin` the same `env` and these `deps`, then
start it with `dx run //bin:serve_bin`:

```starlark
deps = [
    "//:project",  # keep
    "//public",  # keep
],
```

- List the other files in `public/`, such as images, in the `data` of `//public`.
- `bin/console` and `public/index.php` look for `vendor/` one folder up, so the
  app must be at the root of the repository.

## Quality

These tools check PHP by default:

| Tool       | What it does                                                                                           | Override flag                      |
| ---------- | ------------------------------------------------------------------------------------------------------ | ---------------------------------- |
| `prettier` | formats with `@prettier/plugin-php`                                                                    |                                    |
| `phpcs`    | PHP_CodeSniffer 4.0.4 lints with the shipped rules or your own ruleset                                 | `--@rules_dx//config:tool_phpcs`   |
| `phpstan`  | PHPStan 2.3.5 type checks the sources, also of tests and benchmarks; dependencies are scanned, not run | `--@rules_dx//config:tool_phpstan` |
| `typos`    | reports spelling mistakes                                                                              | `--@rules_dx//config:tool_typos`   |

Wrap another binary in a `dx_quality_tool` and pass that to the override flag,
for example:

```sh
dx lint -- --@rules_dx//config:tool_phpcs=//tools:phpcs
```

The [quality commands page](../docs/cli/commands/quality.md) covers the
flags and family setup. To use your own `phpstan.neon` or a baseline, see
[PHPStan config](../docs/cli/commands/config.md#phpstan-config). To choose your
own `phpcs` rules, put a `phpcs.xml` in the workspace root. See
[configs you copy](../docs/cli/commands/config.md#configs-you-copy).

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:site
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each PHP target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## Coverage

On Linux, macOS and Windows, `dx coverage` runs `php_test` with PCOV and
writes LCOV. On Windows, coverage runs on the official windows.php.net NTS
build with the prebuilt `php_pcov.dll`. Every other Windows action uses the
static `spc-max` build. On Linux and macOS, PCOV is the prebuilt `dx-pcov-<os>-<cpu>.so`
release asset, built from source on a platform without a pin.

## API docs

`dx docs` documents the public API of every `php_library`. The pinned
phpDocumentor phar reads the library's own `srcs` on the pinned PHP.

- Public classes, interfaces, traits, enums, functions, methods, properties
  and constants are documented.
- `@internal` and `@ignore` elements are left out.
- Platforms with no pinned PHP are skipped.

Build the API reference of one library:

```sh
bazel build :geometry.docs
```

Set this option on the `php_library` to change it:

- `docs_package` is the package name in the API reference. It defaults to the
  library name.

## Platforms

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the platforms. On
`windows_arm64`, the x64 PHP runs under emulation.

Elsewhere the rules mark their targets incompatible, so a build fails
instead of running the host PHP. Launchers start through a bash script. On
Windows, a small native launcher starts PHP from a descriptor file beside
the `.exe`.

The native launcher is the pinned rules_dx launcher for the host. To build
it from source instead, which needs Rust and C toolchains, add this to the
`.bazelrc`:

```text
common --@rules_dx//config:prebuilt=false
```

That builds every prebuilt rules_dx tool from source.

### Refresh the PHP pins

1. Download each archive from `dl.static-php.dev` and check its SHA-256 against the upstream `.sha256` sidecar.
2. Update `php/pins.json` with the `dl.static-php.dev` URLs only.
3. Run `dx generate --apply`. `dx update` does this itself, but a hand edit does not.

## License

The PHP binary is under the PHP License 3.01. It links extension libraries
that keep their own licenses, such as libxml2, OpenSSL, curl, SQLite and
zlib. static-php-cli lists them in the `license/` folder next to each build.
Composer and PHPUnit are under the MIT and BSD-3-Clause licenses.
