# PHP

Build, run and test PHP code with rules_dx. The
[PHP page](https://devhusdk.github.io/rules_dx/docs/languages/php.html) lists
setup, every rule and the tools dx runs.

## Dependencies

### Composer packages

List your requirements in `composer.json`, then:

```sh
dx generate --apply
dx add --apply composer:monolog/monolog   # or add one and refresh the lock
dx update <set>:<package>                 # resolve one package again
```

dx resolves from Packagist, writes `composer.lock.json` and `composer.lock`
(keeping existing versions that still fit) and adds the `@composer` hub to
`MODULE.bazel`. Depend on packages as `@composer//<vendor>/<name>`, such as
`@composer//psr/http-factory`. Composer never runs at fetch time, and package
scripts and plugins never run.

The lock refuses branches and unstable releases (`@dev`, `@beta`, a
`minimum-stability` other than `stable`), packages that are not on Packagist
(`repositories` is ignored), source-only packages, and a `php` requirement that
excludes the pinned PHP. When no set fits, it names the first conflict.

A package that needs a PHP extension the pinned PHP lacks fails the build. Remove
it, or keep it out of `deps` with
`# gazelle:dx_ignore_import php <import>` and run `dx generate --apply`.

### Autoloading

Each `php_binary` and `php_test` gets a class map of its own sources and its
`deps`, so you don't need a PSR-4 layout. A class from a library that is not in
`deps` fails with `Class "..." not found`.

### Runfiles

PHP finds `data` files through `__DIR__`. A program in `data`, or a file from
another repository, is only in the runfiles (the files Bazel places beside a
program). Put `@rules_dx//php:runfiles` in `deps`:

```php
use Bazel\Runfiles\Runfiles;

$path = Runfiles::create()->rlocation('_main/app/data.txt');
```

`rlocation` returns `null` for a path the manifest doesn't list. `envVars()`
gives a child Bazel program what it needs to find the same runfiles.

## Tests

```python
php_test(
    name = "app_test",
    srcs = ["tests/AppTest.php"],
    bootstrap = "tests/bootstrap.php",
    config = "phpunit.xml",
    deps = [":app"],
)
```

To choose the PHPUnit version, lock `phpunit/phpunit` and add
`"@composer//phpunit/phpunit"` to `deps`; `dx generate` does that for you. Without
it, or when two locks have it and neither is your main `composer` lock, the test
runs the pinned PHPUnit. You need PHPUnit 9.6 or newer, and within 10, 11 and 12
at least 10.5, 11.5 and 12.5. Your `phpunit.xml` must have a schema that version
reads (`phpunit --migrate-configuration` updates it).

`bootstrap` runs before the tests load; the autoloader is ready by then.
Deprecations, notices, warnings, risky tests, unexpected output and an empty
suite all fail. `failOn` settings in `config` don't change that, but
`beStrictAbout` ones do, such as
`beStrictAboutTestsThatDoNotTestAnything="false"`. With PHPUnit 9, 10 or 11, a
deprecation, notice or warning raised outside a test, such as in a data provider,
is printed and does not fail. With PHPUnit 9, a `--test_filter` that matches
nothing passes.

PHPUnit 12 and newer, the pinned one included, do not read annotations in
comments (`@test`, `@dataProvider` and so on). Use the attributes in `PHPUnit\Framework\Attributes`; where only an
annotation marks a test or hook, the test fails and names the attribute to add.

A test runs on a read-only copy of its sources, so write under
`sys_get_temp_dir()`. A test that expects a deprecation with
`expectUserDeprecationMessage()` needs `#[IgnoreDeprecations]`.

### Pest

Write `test()` or `it()` files and lock `pestphp/pest`; `dx generate --apply`
gives each a `php_test` that runs it with Pest:

```starlark
php_test(
    name = "sum_test",
    srcs = ["tests/SumTest.php"],
    deps = [
        ":app",
        "@composer//pestphp/pest",
    ],
)
```

A `php_test` runs Pest when `pestphp/pest` is in its `deps`, directly or not.
`--test_filter`, test reports and coverage work as above. `dx generate` adds
`tests/Pest.php`, `tests/Helpers`, `tests/Expectations` and datasets to the
tests that need them. Snapshot updates and other Pest command-line options are
not supported. Each run prints a `mkdir(): Read-only file system` warning from
Pest's mutation plugin; it doesn't fail the test, and mutation testing does not
run.

## Generate

`dx generate` writes `php_library`, `php_test` and `php_binary`, and you don't
need directives for Composer packages.

- A package gets its own `.php` files and everything under `src/` without a
  `BUILD` file. Folders that use each other in a circle are merged.
- When two libraries in different packages use each other, such as a Laravel
  model and its factory, one gets the other in `deps` and the other gets
  `cycle_srcs`, which names the first one's `<name>.srcs` sources. PHPStan and
  the autoloader see both, and Bazel sees no dependency cycle.
- Tests go in a `tests/` or `test/` folder. Each `*Test.php` there that declares
  a test class, or calls Pest's `test()`, `it()`, `describe()`, `arch()` or
  `todo()`, gets a `php_test`. Other files under `tests/` and `test/` go to
  `<package>_test_support`.
- `dx generate` fails on such a test elsewhere and names the `git mv` to run. This
  includes a `*Test.php` under `src/` that extends a `*TestCase` class or uses
  Pest.
- `autoload-dev.files` and the `bootstrap` of `phpunit.xml` are wired into your
  tests. Each `php_test` gets the nearest `phpunit.xml` as `config`, unless you set
  another one.
- Dependencies come from the classes, functions and constants your code uses, and
  from full class names in strings. `require` and `include` are not read; map
  anything it misses with `# gazelle:resolve php`.
- Tool config files such as `.php-cs-fixer.php`, `rector.php` or `*.neon.php`
  get no target.

### Programs

A `.php` file with a `#!/usr/bin/env php` first line, such a file without an
extension in `bin`, `script` or `scripts`, or a `bin` entry in `composer.json`
becomes a `php_binary`:

```starlark
php_binary(
    name = "area_bin",
    srcs = ["area.php"],
    deps = ["//:geometry"],
)
```

```sh
dx run bin
```

### Files that are not PHP

Put files your code reads in `data`. `dx generate` lists the ones you name after
`__DIR__`. Add others yourself:

```starlark
php_library(
    name = "mail",
    srcs = ["src/Mail.php"],
    data = glob(["templates/**"]),
)
```

`glob` skips folders with their own `BUILD.bazel`, so also list their targets,
such as `//config:yaml_files`. Leave out `vendor/` and secrets such as
`.env.local`, since `data` can reach a remote cache.

### Laravel

`dx generate` writes no program for `artisan`, and can't see what Laravel loads
by path. Add it to the root `BUILD.bazel`; `# keep` stops `dx generate` removing
a dependency:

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

`artisan` needs writable folders. Files are read-only, so point
`LARAVEL_STORAGE_PATH` and the `APP_*_CACHE` variables at a writable folder, set
`APP_KEY` (or list a secret-free `.env` in `data`), and give SQLite a full
`DB_DATABASE` path.

Feature tests need none of this. For a test that extends Laravel's `TestCase`,
`dx generate` adds the app folders to its `deps`. With Laravel and PHPUnit in
`composer.lock`, `php_test` also sets a writable storage and cache folder, and a
test `APP_KEY` when you have no `.env` and `phpunit.xml` names none. A variable
you set yourself wins.

The app can sit below the workspace root. For a test under a folder with
`bootstrap/app.php`, `php_test` sets `APP_BASE_PATH` to that folder.

```sh
dx run //:artisan_bin -- migrate
dx run //:artisan_bin -- serve
```

### Symfony

`dx test` runs a fresh Symfony app's kernel and web tests. When a test extends
`KernelTestCase` or `WebTestCase`, `dx generate` gives it:

- `src`, `config`, `migrations` and `translations`;
- `.env`, `.env.test`, `composer.json`, `templates` and `assets` as `data`;
- every package in `composer.json`, `require-dev` included.

The test gets writable `APP_CACHE_DIR`, `APP_BUILD_DIR`, `APP_SHARE_DIR` and
`APP_LOG_DIR` folders. Run `dx generate --apply` after you add a template or a
config file.

- For SQLite, copy the database to `TEST_TMPDIR` in the test `bootstrap` and set
  `DATABASE_URL`.
- List other files your app reads in the `data` of the test.
- The app must be at the root of the repository.

For commands and a web server, add a `project` target to the root `BUILD.bazel`:

```starlark
php_library(
    name = "project",
    data = [
        ".env",
        "composer.json",
        "//config:yaml_files",
    ] + glob([
        "templates/**",
        "translations/**",
    ]),
    deps = [
        "//config",  # keep
        "@composer//symfony/runtime",  # keep
        "@composer//symfony/twig-bundle",  # keep
        "@composer//symfony/yaml",  # keep
    ],
)
```

Add each package named in `config/bundles.php` or YAML to `deps`.

`bin/console` and `public/index.php` load `vendor/autoload_runtime.php`, which
targets depending on `@composer//symfony/runtime` get. `dx generate` writes
`console_bin`; add `"//:project",  # keep` to its `deps`, and point the four
`APP_*_DIR` variables at writable folders in its `env`:

```sh
dx run //bin:console_bin -- about
```

For a web server, write `bin/serve`:

```php
#!/usr/bin/env php
<?php

$public = escapeshellarg(dirname(__DIR__) . "/public");
passthru(escapeshellarg(PHP_BINARY) . " -n -S 127.0.0.1:8000 -t $public", $code);
exit($code);
```

Run `dx generate --apply`, give `serve_bin` the same `env` and
`deps = ["//:project", "//public"]` (with `# keep`), and start it with
`dx run //bin:serve_bin`. List images and other files in `public/` in the `data`
of `//public`.

## Quality

| Tool       | What it does                        | Override flag                      |
| ---------- | ----------------------------------- | ---------------------------------- |
| `prettier` | formats with `@prettier/plugin-php` |                                    |
| `phpcs`    | lints with PHP_CodeSniffer          | `--@rules_dx//config:tool_phpcs`   |
| `phpstan`  | type checks your sources and tests  | `--@rules_dx//config:tool_phpstan` |
| `typos`    | reports spelling mistakes           | `--@rules_dx//config:tool_typos`   |

```sh
dx lint //app:site
dx lint -- --@rules_dx//config:tool_phpcs=//tools:phpcs
```

With a root `phpcs.xml`, your rules also decide the layout, so `dx format`
leaves PHP files alone. Add a `.prettierrc` to format them with prettier anyway.

`phpstan` checks a target against the signatures and PHPDoc of its `deps`, not
their function bodies. An edit inside a function body rechecks only the targets
that list the file in `srcs`. Traits, classes that extend `*Migration`, `casts`
methods, and functions that call `func_get_args`, `define` or `cancelled` keep
their bodies. A
`bootstrapFiles` entry or extension that reads another target's source file
needs that file in `srcs`.

The override takes a `dx_quality_tool`. A root `phpcs.xml` replaces the shipped
rules; see [configs you copy](../docs/cli/commands/config.md#configs-you-copy)
and [PHPStan config](../docs/cli/commands/config.md#phpstan-config). The
[quality commands page](../docs/cli/commands/quality.md) covers the flags.

Use `dx format` or `dx typecheck` for the other checks. Turn one off with the tag
`no-format`, `no-lint` or `no-typecheck`. Each target declares `<name>.format`,
`<name>.lint` and `<name>.typecheck`, so don't reuse those names.

## Coverage

`dx coverage` runs `php_test` with PCOV and writes LCOV on Linux, macOS and
Windows.

## API docs

```sh
bazel build :geometry.docs
```

`dx docs` documents the public API of every `php_library` with phpDocumentor,
skipping `@internal` and `@ignore`. Set `docs_package` to change the package
name.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
`windows_arm64` runs x64 PHP under emulation. To build the rules_dx tools from
source (needs Rust and C toolchains), add
`common --@rules_dx//config:prebuilt=false` to `.bazelrc`.

### Refresh the PHP pins

For maintainers: download each archive from `dl.static-php.dev`, check its
SHA-256 against the `.sha256` file, update the URLs in `php/pins.json` and run
`dx generate --apply`.

## License

PHP is under the PHP License 3.01, and each build lists the licenses of its
extension libraries in `license/`. Composer and PHPUnit are MIT and
BSD-3-Clause.
