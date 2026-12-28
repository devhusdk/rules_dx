<?php

declare(strict_types=1);

namespace Dx\Bench;

use PHPUnit\Framework\TestCase;

final class BenchTest extends TestCase
{
    public function testRunsPhpBench(): void
    {
        $srcdir = (string) getenv("TEST_SRCDIR");
        $phar = $srcdir . "/" . (string) getenv("DX_PHPBENCH");
        $files = [];
        foreach (explode(" ", (string) getenv("DX_BENCH_FILES")) as $file) {
            $files[] = $srcdir . "/" . $file;
        }
        $out = (string) getenv("TEST_UNDECLARED_OUTPUTS_DIR");
        $dump = $out . "/phpbench.xml";

        $command = array_merge([PHP_BINARY, $phar, "run"], $files, [
            "--progress=none",
            "--dump-file=" . $dump,
            ...self::runOnceFlags(),
        ]);
        $process = proc_open($command, [1 => ["pipe", "w"]], $pipes);
        self::assertNotFalse($process);
        $printed = (string) stream_get_contents($pipes[1]);
        fclose($pipes[1]);
        self::assertSame(0, proc_close($process), $printed);

        $suite = simplexml_load_file($dump);
        self::assertNotFalse($suite);
        $results = [];
        foreach ($suite->xpath("//subject") ?: [] as $subject) {
            foreach ($subject->xpath("variant") ?: [] as $variant) {
                $revs = (int) $variant["revs"];
                $times = [];
                foreach ($variant->xpath("iteration") ?: [] as $iteration) {
                    $times[] = (float) $iteration["time-net"] / $revs / 1e6;
                }
                if ($times === []) {
                    continue;
                }
                $mean = array_sum($times) / count($times);
                $variance = 0.0;
                foreach ($times as $time) {
                    $variance += ($time - $mean) ** 2;
                }
                $results[] = [
                    "name" => (string) $subject["name"],
                    "unit" => "s",
                    "mean" => $mean,
                    "stddev" => sqrt($variance / count($times)),
                    "iterations" => count($times) * $revs,
                ];
            }
        }
        self::assertNotSame([], $results, "phpbench reported no results");
        $report = $out . "/dx-bench.json";
        $json = json_encode(
            ["schema" => "dx-bench/v1", "results" => $results],
            JSON_THROW_ON_ERROR,
        );
        self::assertSame(
            strlen($json),
            file_put_contents($report, $json),
            "cannot write " . $report,
        );
    }

    /**
     * @return list<string>
     */
    private static function runOnceFlags(): array
    {
        if (getenv("DX_BENCH") === "1") {
            return [];
        }

        return [
            "--revs=1",
            "--iterations=1",
            "--warmup=1",
            "--tolerate-failure",
        ];
    }
}
