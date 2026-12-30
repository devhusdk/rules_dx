<?php

declare(strict_types=1);

function fail(string $message): never
{
    fwrite(STDERR, $message . "\n");
    exit(1);
}

function writeFile(string $path, string $text): void
{
    if (file_put_contents($path, $text) !== strlen($text)) {
        fail("cannot write " . $path);
    }
}

/** @return array<string, string> */
function hostEnv(): array
{
    $env = [];
    if (DIRECTORY_SEPARATOR === "\\") {
        foreach (["SystemRoot", "SYSTEMROOT", "TEMP", "TMP"] as $name) {
            $value = getenv($name);
            if ($value !== false) {
                $env[$name] = $value;
            }
        }
    }

    return $env;
}

/**
 * @param non-empty-list<string> $command
 * @param array<string, string> $env
 * @return array{int, string}
 */
function run(array $command, array $env, string $log): array
{
    $pipes = [];
    $null = DIRECTORY_SEPARATOR === "\\" ? "NUL" : "/dev/null";
    $process = proc_open(
        $command,
        [
            0 => ["file", $null, "r"],
            1 => ["pipe", "w"],
            2 => ["file", $log, "w"],
        ],
        $pipes,
        null,
        $env + hostEnv(),
    );
    if ($process === false) {
        fail("cannot start " . $command[0]);
    }
    $out = (string) stream_get_contents($pipes[1]);
    fclose($pipes[1]);
    $code = proc_close($process);
    $errors = (string) file_get_contents($log);
    unlink($log);
    return [$code, $out . $errors];
}

/** @param list<string> $args */
function lint(array $args): void
{
    if (count($args) < 2) {
        fail("usage: tool.php lint <marker> <src>...");
    }
    $errors = [];
    foreach (array_chunk(array_slice($args, 1), 100) as $srcs) {
        [$code, $output] = run(
            [PHP_BINARY, "-n", "-d", "display_errors=stderr", "-l", ...$srcs],
            [],
            $args[0] . ".log",
        );
        if ($code !== 0) {
            $errors[] = trim(
                (string) preg_replace(
                    "/^No syntax errors detected in .*\R?/m",
                    "",
                    $output,
                ),
            );
        }
    }
    if ($errors !== []) {
        fail(implode("\n", $errors));
    }
    writeFile($args[0], "ok\n");
}

function mkdirs(string $dir): void
{
    if (!is_dir($dir) && !mkdir($dir, 0o755, true) && !is_dir($dir)) {
        fail("cannot create " . $dir);
    }
}

function removeTree(string $dir): void
{
    if (!is_dir($dir)) {
        return;
    }
    $entries = scandir($dir);
    if ($entries === false) {
        fail("cannot list " . $dir);
    }
    foreach ($entries as $entry) {
        if ($entry === "." || $entry === "..") {
            continue;
        }
        $path = $dir . "/" . $entry;
        is_dir($path) && !is_link($path) ? removeTree($path) : unlink($path);
    }
    rmdir($dir);
}

/**
 * @param array<string, string> $roots
 * @return array{string, string}|null
 */
function packageOwner(string $path, array $roots): ?array
{
    $dir = $path;
    while (($parent = dirname($dir)) !== $dir && $parent !== ".") {
        if (isset($roots[$parent])) {
            return [$roots[$parent], substr($path, strlen($parent) + 1)];
        }
        $dir = $parent;
    }
    return null;
}

/**
 * @param list<string> $paths
 * @param array<string, array{array<mixed>, string, string}> $packages
 * @return array<string, array<string, string>>
 */
function packageFiles(array $paths, array $packages): array
{
    $roots = [];
    $manifests = [];
    foreach ($packages as $name => [, $root, $manifestPath]) {
        $roots[$root] = $name;
        $manifests[$manifestPath] = true;
    }
    $found = array_fill_keys(array_keys($packages), []);
    foreach ($paths as $path) {
        if (isset($manifests[$path])) {
            continue;
        }
        $owner = packageOwner($path, $roots);
        if ($owner === null) {
            fail("package file " . $path . " lies under no package root");
        }
        $found[$owner[0]][$owner[1]] = $path;
    }
    foreach (array_keys($found) as $name) {
        ksort($found[$name], SORT_STRING);
    }
    return $found;
}

/**
 * @return array{string, array<mixed>}
 */
function readManifest(string $path): array
{
    $manifest = json_decode((string) file_get_contents($path), true);
    if (!is_array($manifest) || !is_string($manifest["name"] ?? null)) {
        fail("bad package manifest " . $path);
    }
    return [$manifest["name"], $manifest];
}

/** @param list<string> $args */
function loaded(array $args): void
{
    if (count($args) !== 1) {
        fail("usage: tool.php loaded <out>");
    }
    writeFile($args[0], implode("\n", get_loaded_extensions()) . "\n");
}

/** @param list<string> $args */
function extensions(array $args): void
{
    if (count($args) < 3) {
        fail("usage: tool.php extensions <marker> <package> <extension>...");
    }
    [$marker, $package] = array_splice($args, 0, 2);
    $loaded = array_map("strtolower", get_loaded_extensions());
    $missing = array_filter(
        $args,
        static fn(string $name): bool => !in_array(
            strtolower($name),
            $loaded,
            true,
        ),
    );
    if ($missing !== []) {
        fail(
            $package .
                " requires PHP extensions that the pinned PHP does not provide: " .
                implode(", ", $missing) .
                "\nRemove the package from composer.json, or keep it out of deps with \"# gazelle:dx_ignore_import php <import>\" in the BUILD.bazel file",
        );
    }
    writeFile($marker, "ok\n");
}

function digest(string $path): string
{
    $digest = is_file($path) ? hash_file("sha256", $path) : false;
    if ($digest === false) {
        fail("cannot read " . $path);
    }
    return $digest;
}

/**
 * @param list<array{string, string}> $data
 * @param array<string, string> $sources
 * @return array<string, string>
 */
function dataFiles(array $data, array $sources): array
{
    $found = [];
    foreach ($data as [$path, $target]) {
        if (is_dir($path)) {
            fail($target . " in data is a folder: list its files with glob()");
        }
        $other = $sources[$target] ?? ($found[$target] ?? $path);
        if ($other !== $path && digest($other) !== digest($path)) {
            fail(
                "two different files for " .
                    $target .
                    ": " .
                    $other .
                    " and " .
                    $path,
            );
        }
        if (!isset($sources[$target])) {
            $found[$target] = $path;
        }
    }
    return $found;
}

/**
 * @param list<string> $args
 * @return array{array<string, string>, array<string, string>, list<string>, array<string, array{array<mixed>, string, string}>, list<string>, ?string, bool}
 */
function autoloadInputs(array $args): array
{
    $staged = [];
    $data = [];
    $files = [];
    $packages = [];
    $packagePaths = [];
    $bootstrap = null;
    $isTest = false;
    while ($args !== []) {
        $flag = array_shift($args);
        if ($flag === "--src" && count($args) >= 2) {
            [$path, $target] = array_splice($args, 0, 2);
            $staged[$target] = $path;
        } elseif ($flag === "--data" && count($args) >= 2) {
            [$path, $target] = array_splice($args, 0, 2);
            $data[] = [$path, $target];
        } elseif ($flag === "--bootstrap" && count($args) >= 2) {
            [$path, $bootstrap] = array_splice($args, 0, 2);
            $staged[$bootstrap] = $path;
        } elseif ($flag === "--test") {
            $isTest = true;
        } elseif ($flag === "--file" && $args !== []) {
            $files[] = array_shift($args);
        } elseif ($flag === "--package" && count($args) >= 2) {
            [$manifestPath, $root] = array_splice($args, 0, 2);
            [$name, $manifest] = readManifest($manifestPath);
            if (isset($packages[$name]) && $packages[$name][1] !== $root) {
                fail(
                    "package " .
                        $name .
                        " comes from two repositories: " .
                        $packages[$name][1] .
                        " and " .
                        $root,
                );
            }
            $packages[$name] = [$manifest, $root, $manifestPath];
        } elseif ($flag === "--package-file" && $args !== []) {
            $packagePaths[] = array_shift($args);
        } else {
            fail("unexpected argument " . $flag);
        }
    }
    ksort($staged, SORT_STRING);
    ksort($packages, SORT_STRING);
    return [
        $staged,
        dataFiles($data, $staged),
        $files,
        $packages,
        $packagePaths,
        $bootstrap,
        $isTest,
    ];
}

function stage(string $path, string $target): void
{
    mkdirs(dirname($target));
    if (!copy($path, $target)) {
        fail("cannot stage " . $path);
    }
}

function writeBootstrap(string $out, ?string $bootstrap): void
{
    $script =
        "<?php\n\nrequire __DIR__ . '/autoload.php';\nif ((int) \\PHPUnit\\Runner\\Version::id() >= 12) {\n    Dx\\PhpUnit\\UnreadAnnotations::register();\n}\n";
    if ($bootstrap === null) {
        writeFile($out . "/vendor/bootstrap.php", $script);
        return;
    }
    writeFile(
        $out . "/vendor/bootstrap.php",
        $script .
            "require dirname(__DIR__) . '/" .
            addcslashes($bootstrap, "'\\") .
            "';\n",
    );
    for ($dir = dirname($bootstrap); $dir !== "."; $dir = dirname($dir)) {
        $levels = substr_count($dir, "/") + 2;
        $forward = $out . "/" . $dir . "/vendor/autoload.php";
        if (!is_file($forward)) {
            mkdirs(dirname($forward));
            writeFile(
                $forward,
                "<?php\n\nreturn require dirname(__DIR__, " .
                    $levels .
                    ") . '/vendor/autoload.php';\n",
            );
        }
    }
}

/**
 * @param array<mixed> $manifest
 * @return array<string, string>
 */
function packageLinks(array $manifest, string $kind): array
{
    $links = [];
    $entries = $manifest[$kind] ?? [];
    foreach (is_array($entries) ? $entries : [] as $target => $constraint) {
        if (is_string($constraint) && str_contains((string) $target, "/")) {
            $links[(string) $target] = $constraint;
        }
    }
    return $links;
}

/**
 * @param array<string, array{array<mixed>, string, string}> $packages
 * @return array<string, array<string, mixed>>
 */
function virtualVersions(array $packages, string $kind, string $key): array
{
    $constraints = [];
    foreach ($packages as [$manifest]) {
        foreach (packageLinks($manifest, $kind) as $target => $constraint) {
            $version = $manifest["version"] ?? null;
            $constraints[$target][] =
                $constraint === "self.version" && is_string($version)
                    ? $version
                    : $constraint;
        }
    }
    return array_map(
        static fn(array $found): array => [
            "dev_requirement" => false,
            $key => array_values(array_unique($found)),
        ],
        $constraints,
    );
}

/** @param array<string, array{array<mixed>, string, string}> $packages */
function writeInstalledVersions(
    string $out,
    string $composer,
    array $packages,
): void {
    $root = [
        "pretty_version" => "0.0.0",
        "version" => "0.0.0.0",
        "reference" => null,
        "type" => "library",
        "install_path" => "../..",
        "aliases" => [],
    ];
    $versions = ["dx/autoload" => $root + ["dev_requirement" => false]];
    foreach ($packages as $name => [$manifest]) {
        $versions[$name] = [
            "pretty_version" => $manifest["version"] ?? null,
            "version" => $manifest["version_normalized"] ?? null,
            "reference" => null,
            "type" => $manifest["type"] ?? "library",
            "install_path" => "../" . $name,
            "aliases" => [],
            "dev_requirement" => false,
        ];
    }
    $versions = array_replace_recursive(
        $versions,
        virtualVersions($packages, "replace", "replaced"),
        virtualVersions($packages, "provide", "provided"),
    );
    ksort($versions, SORT_STRING);
    $installed = json_encode(
        [
            "root" => ["name" => "dx/autoload"] + $root + ["dev" => true],
            "versions" => $versions,
        ],
        JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR,
    );
    writeFile(
        $out . "/vendor/composer/installed.php",
        <<<PHP
        <?php

        \$installed = json_decode(<<<'JSON'
        {$installed}
        JSON, true);
        \$installed['root']['install_path'] = __DIR__ . '/' . \$installed['root']['install_path'];
        foreach (\$installed['versions'] as \$name => \$version) {
            if (isset(\$version['install_path'])) {
                \$installed['versions'][\$name]['install_path'] = __DIR__ . '/' . \$version['install_path'];
            }
        }

        return \$installed;

        PHP
        ,
    );
    stage(
        "phar://" . $composer . "/src/Composer/InstalledVersions.php",
        $out . "/vendor/composer/InstalledVersions.php",
    );
}

/** @param list<string> $args */
function package(array $args): void
{
    if (count($args) < 2) {
        fail("usage: tool.php package <out dir> <package root> <path>...");
    }
    [$out, $root] = array_splice($args, 0, 2);
    foreach ($args as $path) {
        if (!str_starts_with($path, $root . "/")) {
            fail("package file " . $path . " lies outside " . $root);
        }
        stage($path, $out . substr($path, strlen($root)));
    }
}

function prepareLoader(string $file, string $suffix): void
{
    $source = (string) file_get_contents($file);
    $require = "require_once __DIR__ . '/composer/autoload_real.php';\n";
    if (!str_contains($source, $require)) {
        fail("composer wrote an autoload.php without " . trim($require));
    }
    $class = "ComposerAutoloaderInit" . $suffix;
    // Why: on Windows without symlinks a runfiles tree holds copies of files
    // and junctions to folders, so PHP can load this file from two paths.
    $guard =
        "if (class_exists('" .
        $class .
        "', false)) {\n    return " .
        $class .
        "::getLoader();\n}\n\n";
    $return = "return " . $class . "::getLoader();\n";
    if (!str_ends_with($source, $return)) {
        fail("composer wrote an autoload.php that does not end in " . $return);
    }
    $source = substr($source, 0, -strlen($return));
    writeFile(
        $file,
        str_replace($require, $guard . $require, $source) .
            <<<'PHP'
            return (static function (\Composer\Autoload\ClassLoader $loader) {
                if (DIRECTORY_SEPARATOR !== '\\') {
                    return $loader;
                }
                // Why: on Windows without symlinks a vendor folder is a junction to a
                // junction. An autoloaded file keeps the path behind the first, and
                // include_once of the same file follows both and declares it again.
                $folders = [];
                $classes = [];
                foreach ($loader->getClassMap() as $class => $path) {
                    if (preg_match('~^(.+/\.\./[^/]+/[^/]+)(/.+)$~', $path, $parts) !== 1) {
                        continue;
                    }
                    [, $folder, $rest] = $parts;
                    if (!isset($folders[$folder])) {
                        $next = $folder;
                        do {
                            $last = $next;
                            $next = realpath($last) ?: $last;
                        } while ($next !== $last);
                        $folders[$folder] = $next;
                    }
                    $classes[$class] = $folders[$folder] . $rest;
                }
                $loader->addClassMap($classes);

                return $loader;
            })(
            PHP
            .
            $class .
            "::getLoader());\n",
    );
}

function stageAutoloader(string $work, string $out): void
{
    foreach (["composer.json", "vendor/autoload.php"] as $path) {
        stage($work . "/" . $path, $out . "/" . $path);
    }
    mkdirs($out . "/vendor/composer");
    foreach (["autoload_files.php", "include_paths.php"] as $optional) {
        writeFile(
            $out . "/vendor/composer/" . $optional,
            "<?php\n\nreturn [];\n",
        );
    }
    foreach (scandir($work . "/vendor/composer") ?: [] as $file) {
        if (is_file($work . "/vendor/composer/" . $file)) {
            stage(
                $work . "/vendor/composer/" . $file,
                $out . "/vendor/composer/" . $file,
            );
        }
    }
}

/** @return array<mixed>|false */
function runtimeOptions(string $manifestPath): array|false
{
    $manifest = json_decode((string) file_get_contents($manifestPath), true);
    if (!is_array($manifest)) {
        fail("composer.json in data is not a JSON object");
    }
    $extra = $manifest["extra"] ?? [];
    $options = is_array($extra) ? $extra["runtime"] ?? [] : [];
    if (!is_array($options) && $options !== false) {
        fail("extra.runtime in composer.json is not an object or false");
    }
    return $options;
}

/** @param array<mixed> $options */
function runtimeText(array $options, string $key): ?string
{
    $text = $options[$key] ?? null;
    if ($text !== null && !is_string($text)) {
        fail("extra.runtime." . $key . " in composer.json is not a string");
    }
    return $text;
}

function runtimeTemplate(string $work, string $out, ?string $custom): string
{
    $name =
        $custom ?? "vendor/symfony/runtime/Internal/autoload_runtime.template";
    foreach ([$out, $work] as $root) {
        if (is_file($root . "/" . $name)) {
            return (string) file_get_contents($root . "/" . $name);
        }
    }
    fail(
        $custom === null
            ? "the locked symfony/runtime has no " . $name
            : "extra.runtime.autoload_template in composer.json names " .
                $custom .
                ", which is not in data",
    );
}

function quoted(string $text): string
{
    return "'" . addcslashes($text, "'\\") . "'";
}

function runtimeProjectDir(string $out, string $custom): string
{
    $root = (string) realpath($out);
    $dir = realpath($out . "/" . $custom);
    if (
        $dir === false ||
        !str_starts_with(
            $dir . DIRECTORY_SEPARATOR,
            $root . DIRECTORY_SEPARATOR,
        )
    ) {
        fail(
            "extra.runtime.project_dir in composer.json names a folder that holds no file of srcs or data",
        );
    }
    $below = strtr(substr($dir, strlen($root)), "\\", "/");
    return "dirname(__DIR__)" .
        ($below === "" ? "" : "." . quoted($below . "/"));
}

function writeRuntime(string $work, string $out): void
{
    stage(
        $work . "/vendor/autoload.php",
        $out . "/vendor/autoload_prepend.php",
    );
    $target = $out . "/vendor/autoload_runtime.php";
    if (is_file($target)) {
        return;
    }
    $options = runtimeOptions($out . "/composer.json");
    if ($options === false) {
        writeFile(
            $target,
            "<?php\n\nthrow new LogicException('extra.runtime in composer.json is false, so there is no Symfony runtime.');\n",
        );
        return;
    }
    $class = runtimeText($options, "class");
    $template = runtimeText($options, "autoload_template");
    $projectDir = runtimeProjectDir(
        $out,
        runtimeText($options, "project_dir") ?? "",
    );
    unset(
        $options["autoload_template"],
        $options["class"],
        $options["project_dir"],
    );
    $json = json_encode(
        $options,
        JSON_PRESERVE_ZERO_FRACTION | JSON_THROW_ON_ERROR,
    );
    writeFile(
        $target,
        strtr(runtimeTemplate($work, $out, $template), [
            "%project_dir%" => $projectDir,
            "%runtime_class%" => quoted(
                $class ?? "Symfony\\Component\\Runtime\\SymfonyRuntime",
            ),
            "%runtime_options%" =>
                "[...json_decode(" .
                quoted($json) .
                ", true), 'project_dir' => " .
                $projectDir .
                "]",
        ]),
    );
}

/**
 * @param array<string, array{array<mixed>, string, string}> $packages
 * @param array<string, array<string, string>> $packageFiles
 * @return list<array<mixed>>
 */
function stagePackages(
    array $packages,
    array $packageFiles,
    string $work,
): array {
    $installed = [];
    foreach ($packages as $name => [$manifest]) {
        foreach ($packageFiles[$name] as $rel => $path) {
            stage($path, $work . "/vendor/" . $name . "/" . $rel);
        }
        $manifest["install-path"] = "../" . $name;
        $installed[] = $manifest;
    }
    return $installed;
}

/** @param list<string> $args */
function autoload(array $args): void
{
    if (count($args) < 3) {
        fail(
            "usage: tool.php autoload <composer.phar> <out dir> <suffix> [--src <path> <staged>]... [--data <path> <staged>]... [--file <staged>]... [--package <manifest> <root>]... [--package-file <path>]... [--test] [--bootstrap <path> <staged>]",
        );
    }
    [$composer, $out, $suffix] = array_splice($args, 0, 3);
    [
        $staged,
        $data,
        $files,
        $packages,
        $packagePaths,
        $bootstrap,
        $isTest,
    ] = autoloadInputs($args);
    $work = $out . ".work";
    removeTree($work);
    $packageFiles = packageFiles($packagePaths, $packages);
    $installed = stagePackages($packages, $packageFiles, $work);
    foreach ($staged as $target => $path) {
        stage($path, $work . "/" . $target);
        stage($path, $out . "/" . $target);
    }
    $manifest = [
        "name" => "dx/autoload",
        "version" => "0.0.0",
        "autoload" => ["classmap" => array_keys($staged)],
        "config" => [
            "autoloader-suffix" => $suffix,
            "platform-check" => false,
        ],
    ];
    if ($files !== []) {
        $manifest["autoload"]["files"] = array_values(array_unique($files));
    }
    $flags = JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR;
    mkdirs($work . "/vendor/composer");
    writeFile($work . "/composer.json", json_encode($manifest, $flags) . "\n");
    writeFile(
        $work . "/vendor/composer/installed.json",
        json_encode(
            [
                "packages" => $installed,
                "dev" => true,
                "dev-package-names" => [],
            ],
            $flags,
        ) . "\n",
    );
    $home = sys_get_temp_dir() . "/dx-composer-" . bin2hex(random_bytes(8));
    mkdirs($home . "/cache");
    $env = [
        "COMPOSER_ALLOW_SUPERUSER" => "1",
        "COMPOSER_CACHE_DIR" => $home . "/cache",
        "COMPOSER_DISABLE_NETWORK" => "1",
        "COMPOSER_HOME" => $home,
        "COMPOSER_NO_AUDIT" => "1",
        "COMPOSER_NO_INTERACTION" => "1",
        "COMPOSER_ROOT_VERSION" => "0.0.0",
        "HOME" => $home,
        "PATH" => "/nonexistent",
    ];
    [$code, $output] = run(
        [
            PHP_BINARY,
            "-n",
            $composer,
            "dump-autoload",
            "--classmap-authoritative",
            "--no-scripts",
            "--no-plugins",
            "--no-ansi",
            "--working-dir=" . $work,
        ],
        $env,
        $home . "/errors.log",
    );
    removeTree($home);
    if ($code !== 0) {
        removeTree($work);
        fail("composer dump-autoload failed:\n" . trim($output));
    }
    prepareLoader($work . "/vendor/autoload.php", $suffix);
    stageAutoloader($work, $out);
    foreach ($data as $target => $path) {
        stage($path, $out . "/" . $target);
    }
    if (($packageFiles["symfony/runtime"] ?? []) !== []) {
        writeRuntime($work, $out);
    }
    removeTree($work);
    writeInstalledVersions($out, $composer, $packages);
    if ($isTest) {
        writeBootstrap($out, $bootstrap);
    }
}

/**
 * @param list<string> $args
 * @return list<string>
 */
function expandParamFile(array $args): array
{
    if (count($args) !== 1 || !str_starts_with($args[0], "@")) {
        return $args;
    }
    $lines = file(substr($args[0], 1), FILE_IGNORE_NEW_LINES);
    if ($lines === false) {
        fail("cannot read " . substr($args[0], 1));
    }
    return array_map(
        static fn(string $line): string => rtrim($line, "\r"),
        $lines,
    );
}

$argv ??= [];
$command = $argv[1] ?? "";
$rest = array_slice($argv, 2);
match ($command) {
    "lint" => lint(expandParamFile($rest)),
    "autoload" => autoload(expandParamFile($rest)),
    "extensions" => extensions($rest),
    "loaded" => loaded($rest),
    "package" => package(expandParamFile($rest)),
    default => fail(
        "usage: tool.php lint|autoload|extensions|loaded|package ...",
    ),
};
