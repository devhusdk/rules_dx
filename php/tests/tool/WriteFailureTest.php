<?php

declare(strict_types=1);

namespace Dx\Tests\Tool;

use Bazel\Runfiles\Runfiles;
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;

final class WriteFailureTest extends TestCase
{
    /** @return array<string, array{string, list<string>}> */
    public static function writes(): array
    {
        $tool = "_main/php/private/tool.php";
        $autoload = [$tool, "autoload", "{composer}", "{work}/out", "Suffix"];
        return [
            "lint marker" => [
                "marker",
                [$tool, "lint", "{work}/marker", "{work}/a.php"],
            ],
            "loaded extensions" => ["list", [$tool, "loaded", "{work}/list"]],
            "extension marker" => [
                "marker",
                [$tool, "extensions", "{work}/marker", "a/b", "core"],
            ],
            "installed versions" => [
                "out/vendor/composer/installed.php",
                $autoload,
            ],
            "test bootstrap" => [
                "out/vendor/bootstrap.php",
                [...$autoload, "--test"],
            ],
            "empty include paths" => [
                "out/vendor/composer/include_paths.php",
                $autoload,
            ],
            "PHPStan settings" => [
                "unchecked.neon",
                [
                    "_main/php/private/tools/phpstan_autoload.php",
                    "-c",
                    "{work}/dx.neon",
                ],
            ],
        ];
    }

    /** @param list<string> $command */
    #[DataProvider("writes")]
    public function testFailsWhenAnOutputCannotBeWritten(
        string $blocked,
        array $command,
    ): void {
        $work = getenv("TEST_TMPDIR") . "/" . bin2hex(random_bytes(8));
        $target = $work . "/" . $blocked;
        self::assertTrue(mkdir($target, 0o777, true));
        self::assertNotFalse(file_put_contents($work . "/a.php", "<?php\n"));
        $runfiles = Runfiles::create();
        $command[0] = (string) $runfiles->rlocation($command[0]);
        $command = str_replace(
            ["{composer}", "{work}"],
            [
                (string) $runfiles->rlocation("php_composer/composer.phar"),
                $work,
            ],
            $command,
        );
        $log = $work . "/log";
        $pipes = [];
        $process = proc_open(
            [(string) realpath((string) getenv("PHP")), "-n", ...$command],
            [1 => ["file", $log, "a"], 2 => ["file", $log, "a"]],
            $pipes,
        );
        self::assertNotFalse($process);
        $code = proc_close($process);
        $printed = (string) file_get_contents($log);

        self::assertNotSame(0, $code, $printed);
        self::assertStringContainsString("cannot write " . $target, $printed);
    }
}
