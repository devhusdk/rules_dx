<?php

declare(strict_types=1);

namespace Dx\PhpUnit;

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
 * PHPUnit 9 runs only the first path it is given, so several test files become one suite.
 *
 * @param list<string> $argv
 * @return list<string>
 */
function oneSuite(array $argv): array
{
    $files = [];
    $rest = [];
    foreach ($argv as $at => $argument) {
        if (
            $at > 0 &&
            $argv[$at - 1] !== "--bootstrap" &&
            str_ends_with($argument, ".php") &&
            is_file($argument)
        ) {
            $files[] = $argument;
        } else {
            $rest[] = $argument;
        }
    }
    if (count($files) < 2) {
        return $argv;
    }
    $scratch = getenv("TEST_TMPDIR");
    $dir =
        ($scratch === false ? sys_get_temp_dir() : $scratch) .
        "/dx-phpunit-" .
        getmypid();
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
    if (
        (!is_dir($dir) && !mkdir($dir)) ||
        file_put_contents($suite, $code) !== strlen($code)
    ) {
        fail("cannot write " . $suite);
    }

    return [...$rest, $suite];
}

$argv = commandLine();
$at = array_search("--bootstrap", $argv, true);
if ($at === false || !isset($argv[$at + 1])) {
    fail("usage: phpunit_runner.php --bootstrap <vendor/bootstrap.php> ...");
}
define("PHPUNIT_COMPOSER_INSTALL", dirname($argv[$at + 1]) . "/autoload.php");
require PHPUNIT_COMPOSER_INSTALL;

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
$run = $major === 9 ? "PHPUnit\\TextUI\\Command::main" : null;
if ($run !== null) {
    if (!is_callable($run)) {
        fail("PHPUnit " . $version . " has no " . $run);
    }
    $run();
    exit(0);
}
exit(new \PHPUnit\TextUI\Application()->run($argv));
