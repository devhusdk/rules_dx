<?php

declare(strict_types=1);

namespace Dx\PhpUnit;

use Composer\Autoload\ClassLoader;
use PHPUnit\Runner\Version;

const OLDEST = [9 => "9.6", 10 => "10.5", 11 => "11.5", 12 => "12.5"];

const SINCE_13 = [
    "--do-not-cache-test-index",
    "--do-not-record-test-run-history",
];

const SINCE_10 = [
    "--fail-on-empty-test-suite",
    "--fail-on-deprecation",
    "--fail-on-notice",
    "--fail-on-phpunit-warning",
];

function fail(string $message): never
{
    fwrite(STDERR, $message . "\n");
    exit(1);
}

/** @return list<string> */
function commandLine(): array
{
    $argv = $_SERVER["argv"] ?? null;

    return is_array($argv)
        ? array_values(array_filter($argv, is_string(...)))
        : [];
}

/**
 * @param list<string> $argv
 * @return list<string>
 */
function supported(array $argv, int $major): array
{
    if ($major >= 13) {
        return $argv;
    }
    $unknown = $major < 10 ? [...SINCE_13, ...SINCE_10] : SINCE_13;
    [$runner, $rest] = [array_slice($argv, 0, 1), array_slice($argv, 1)];

    return [
        ...$runner,
        "--do-not-cache-result",
        ...array_diff($rest, $unknown),
    ];
}

function quoted(string $text): string
{
    return addcslashes($text, "'\\");
}

/**
 * @param list<string> $argv
 * @return list<string>
 */
function testFiles(array $argv): array
{
    $files = [];
    foreach ($argv as $at => $argument) {
        if (
            $at > 0 &&
            $argv[$at - 1] !== "--bootstrap" &&
            str_ends_with($argument, ".php") &&
            is_file($argument)
        ) {
            $files[] = $argument;
        }
    }

    return $files;
}

function scratch(): string
{
    $scratch = getenv("TEST_TMPDIR");

    return $scratch === false ? sys_get_temp_dir() : $scratch;
}

function writeScratch(string $path, string $text): void
{
    $dir = dirname($path);
    if (
        (!is_dir($dir) && !mkdir($dir, 0700, true)) ||
        file_put_contents($path, $text) !== strlen($text)
    ) {
        fail("cannot write " . $path);
    }
}

/**
 * PHPUnit 9 runs only the first path it is given, so several test files become one suite.
 *
 * @param list<string> $argv
 * @return list<string>
 */
function oneSuite(array $argv): array
{
    $files = testFiles($argv);
    $rest = array_values(array_diff($argv, $files));
    if (count($files) < 2) {
        return $argv;
    }
    $dir = scratch() . "/dx-phpunit-" . getmypid();
    $suite = $dir . "/DxTestFiles.php";
    $code =
        "<?php\n\nfinal class DxTestFiles\n{\n" .
        "    public static function suite(): \\PHPUnit\\Framework\\TestSuite\n    {\n" .
        "        \$suite = new \\PHPUnit\\Framework\\TestSuite('DxTestFiles');\n" .
        "        foreach (['" .
        implode("', '", array_map(quoted(...), $files)) .
        "'] as \$file) {\n" .
        "            \$suite->addTestFile(\$file);\n" .
        "        }\n\n        return \$suite;\n    }\n}\n";
    writeScratch($suite, $code);

    return [...$rest, $suite];
}

/** @return array<mixed> */
function manifest(string $file): array
{
    $decoded = json_decode((string) file_get_contents($file), true);
    if (!is_array($decoded)) {
        fail("cannot read " . $file);
    }

    return $decoded;
}

/** @return list<mixed> */
function declaredPlugins(string $file): array
{
    if (!is_file($file)) {
        return [];
    }
    $extra = manifest($file)["extra"] ?? null;
    $pest = is_array($extra) ? $extra["pest"] ?? null : null;
    $listed = is_array($pest) ? $pest["plugins"] ?? null : null;

    return is_array($listed) ? array_values($listed) : [];
}

/** @return list<mixed> */
function pestPlugins(string $vendor): array
{
    $installed = $vendor . "/composer/installed.json";
    $packages = manifest($installed)["packages"] ?? null;
    if (!is_array($packages)) {
        fail("cannot read " . $installed);
    }
    $plugins = [];
    foreach ($packages as $package) {
        $name = is_array($package) ? $package["name"] ?? null : null;
        if (is_string($name)) {
            array_push(
                $plugins,
                ...declaredPlugins($vendor . "/" . $name . "/composer.json"),
            );
        }
    }

    return $plugins;
}

function slashed(string $path): string
{
    return str_replace(DIRECTORY_SEPARATOR, "/", $path);
}

/**
 * @param array<string, string> $files
 * @return array{string, string}
 */
function pestFolders(array $files, string $tree): array
{
    $file = array_key_first($files);
    if ($file === null) {
        return [$tree, "."];
    }
    $first = slashed(dirname($files[$file]));
    [$staged, $dir] = [slashed(dirname($file)), $first];
    while (str_starts_with($staged, slashed($tree) . "/")) {
        if (in_array(basename($dir), ["tests", "test"], true)) {
            return [dirname($dir), basename($dir)];
        }
        [$staged, $dir] = [dirname($staged), dirname($dir)];
    }

    return [$first, "."];
}

/** @param list<string> $argv */
function pest(array $argv, string $vendor): int
{
    $scratch = scratch() . "/dx-pest-" . getmypid();
    writeScratch(
        $scratch . "/pest-plugins.json",
        json_encode(pestPlugins($vendor), JSON_THROW_ON_ERROR),
    );
    writeScratch($scratch . "/bin/.keep", "");
    $GLOBALS["_composer_bin_dir"] = $scratch . "/bin";

    $files = [];
    foreach (testFiles($argv) as $file) {
        $files[$file] = (string) realpath($file);
    }
    $argv = array_map(
        static fn(string $argument): string => $files[$argument] ?? $argument,
        $argv,
    );
    $none = array_search("--no-configuration", $argv, true);
    if ($none !== false) {
        writeScratch($scratch . "/phpunit.xml", "<phpunit/>\n");
        array_splice($argv, $none, 1, [
            "--configuration",
            $scratch . "/phpunit.xml",
        ]);
    }
    $argv = [...$argv, "--ci", "--cache-directory", $scratch . "/cache"];
    $_SERVER["argv"] = $argv;

    [$root, $tests] = pestFolders($files, dirname($vendor));
    $suite = ["Pest\\TestSuite", "getInstance"];
    $boot = ["Pest\\Kernel", "boot"];
    $input = "Symfony\\Component\\Console\\Input\\ArgvInput";
    $output = "Symfony\\Component\\Console\\Output\\ConsoleOutput";
    if (
        !is_callable($suite) ||
        !is_callable($boot) ||
        !class_exists($input) ||
        !class_exists($output)
    ) {
        fail("pestphp/pest has no Pest\\Kernel");
    }
    $kernel = $boot($suite($root, $tests), new $input($argv), new $output());
    $handle = [$kernel, "handle"];
    if (!is_callable($handle)) {
        fail("pestphp/pest has no Pest\\Kernel::handle");
    }
    $code = $handle($argv, $argv);

    return is_int($code) ? $code : 1;
}

function setDefault(string $name, string $value): void
{
    if (getenv($name) !== false) {
        return;
    }
    putenv($name . "=" . $value);
    $_ENV[$name] = $value;
    $_SERVER[$name] = $value;
}

/** @param list<string> $argv */
function namesAppKey(array $argv): bool
{
    $at = array_search("--configuration", $argv, true);
    $config = $at === false ? "phpunit.xml" : $argv[$at + 1] ?? "";

    return is_file($config) &&
        str_contains((string) file_get_contents($config), "APP_KEY");
}

// Why: Laravel reads a cache path as absolute only when it starts with a slash, so a Windows drive letter must go.
function slashRooted(string $path, string $cwd): string
{
    return preg_match("/^[A-Za-z]:/", $path) === 1 &&
        strncasecmp($path, $cwd, 2) === 0
        ? substr($path, 2)
        : $path;
}

/**
 * @param list<string> $argv
 */
function writableLaravel(array $argv): void
{
    if (!class_exists("Illuminate\\Foundation\\Application")) {
        return;
    }
    $storage = scratch() . "/dx-laravel/storage";
    foreach (
        [
            "app",
            "logs",
            "framework/cache/data",
            "framework/sessions",
            "framework/testing",
            "framework/views",
        ]
        as $folder
    ) {
        writeScratch($storage . "/" . $folder . "/.keep", "");
    }
    setDefault("LARAVEL_STORAGE_PATH", $storage);
    foreach (["config", "events", "packages", "routes", "services"] as $cache) {
        setDefault(
            "APP_" . strtoupper($cache) . "_CACHE",
            slashRooted(scratch(), (string) getcwd()) .
                "/dx-laravel/cache/" .
                $cache .
                ".php",
        );
    }
    writeScratch(scratch() . "/dx-laravel/cache/.keep", "");
    if (!is_file(".env") && !namesAppKey($argv)) {
        setDefault("APP_KEY", "base64:" . base64_encode(str_repeat("dx", 16)));
    }
}

/** @param list<string> $files */
function laravelBasePath(array $files): void
{
    if (!class_exists("Illuminate\\Foundation\\Application")) {
        return;
    }
    foreach ($files as $file) {
        $dir = dirname($file);
        while (
            !is_file($dir . "/bootstrap/app.php") &&
            dirname($dir) !== $dir
        ) {
            $dir = dirname($dir);
        }
        if (is_file($dir . "/bootstrap/app.php")) {
            setDefault("APP_BASE_PATH", (string) realpath($dir));

            return;
        }
    }
}

function writableSymfony(): void
{
    if (!class_exists("Symfony\\Bundle\\FrameworkBundle\\FrameworkBundle")) {
        return;
    }
    foreach (["cache", "build", "share", "log"] as $folder) {
        setDefault(
            "APP_" . strtoupper($folder) . "_DIR",
            scratch() . "/dx-symfony/" . $folder,
        );
    }
}

function loadOwnClassesByTheirRealPaths(mixed $loader): void
{
    if (!($loader instanceof ClassLoader)) {
        fail("vendor/autoload.php did not return the Composer loader");
    }
    $resolved = [];
    foreach ($loader->getClassMap() as $class => $file) {
        if (
            !str_starts_with($class, "PHPUnit\\") &&
            !str_starts_with($class, "SebastianBergmann\\")
        ) {
            continue;
        }
        // Why: on Windows without symlinks a runfiles tree has a junction to a
        // junction, and one realpath call follows only the first. PHPUnit's
        // preload would declare a class again under the second path.
        do {
            $previous = $file;
            $file = realpath($previous) ?: $previous;
        } while ($file !== $previous);
        $resolved[$class] = $file;
    }
    $loader->addClassMap($resolved);
}

$argv = commandLine();
$at = array_search("--bootstrap", $argv, true);
if ($at === false || !isset($argv[$at + 1])) {
    fail("usage: phpunit_runner.php --bootstrap <vendor/bootstrap.php> ...");
}
$vendor = dirname($argv[$at + 1]);
$pest = is_dir($vendor . "/pestphp/pest");
if ($pest) {
    $_SERVER["COLLISION_PRINTER"] = "DefaultPrinter";
}
$autoload = $vendor . "/autoload.php";
if (!$pest) {
    // Why: PHPUnit preloads its own classes when this is set, and Pest has
    // already declared replacements for some of them.
    define("PHPUNIT_COMPOSER_INSTALL", $autoload);
}
$loader = require $autoload;
if (!$pest) {
    loadOwnClassesByTheirRealPaths($loader);
}
writableLaravel($argv);
laravelBasePath(testFiles($argv));
writableSymfony();

$version = Version::id();
$major = (int) $version;
$oldest = $major < 9 ? OLDEST[9] : OLDEST[$major] ?? null;
if ($oldest !== null && version_compare($version, $oldest, "<")) {
    fail(
        "php_test needs PHPUnit " .
            $oldest .
            " or newer, and composer.lock holds " .
            $version,
    );
}
$argv = supported($argv, $major);
if ($major === 9) {
    $argv = oneSuite($argv);
}
$_SERVER["argv"] = $argv;
if ($pest) {
    exit(pest($argv, $vendor));
}
$run = $major === 9 ? "PHPUnit\\TextUI\\Command::main" : null;
if ($run !== null) {
    if (!is_callable($run)) {
        fail("PHPUnit " . $version . " has no " . $run);
    }
    $run();
    exit(0);
}
exit((new \PHPUnit\TextUI\Application())->run($argv));
