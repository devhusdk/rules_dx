<?php

declare(strict_types=1);

namespace Fixture\Data\Tests;

use Bazel\Runfiles\Runfiles;
use Fixture\Data\Reader;
use Fixture\Data\SourceAndData;
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;

final class DataTest extends TestCase
{
    /** @return iterable<string, array{string, string}> */
    public static function files(): iterable
    {
        yield "beside the class of a library" => ["library.txt", "library"];
        yield "of the test" => ["../test/own.txt", "test"];
        yield "a dotfile" => ["../test/.settings", "dotfile"];
        yield "of another package" => ["../config/settings.txt", "package"];
        yield "generated" => ["generated.txt", "generated"];
        yield "in a generated folder" => [
            "../vendor/dx/data/nested/deep.txt",
            "tree",
        ];
    }

    #[DataProvider("files")]
    public function testADataFileLiesBesideTheSources(
        string $path,
        string $text,
    ): void {
        $this->assertSame($text, Reader::read($path));
    }

    public function testADataFileOfALibraryIsInRunfiles(): void
    {
        $path = Runfiles::create()->rlocation(
            "_main/php/tests/fixtures/data/src/library.txt",
        );
        $this->assertIsString($path);
        $this->assertStringEqualsFile($path, "library\n");
    }

    public function testOnlySourcesJoinTheClassMap(): void
    {
        $this->assertTrue(class_exists(SourceAndData::class));
        $this->assertFileExists(dirname(__DIR__) . "/src/DataOnly.php");
        $this->assertFalse(class_exists("Fixture\\Data\\DataOnly"));
    }

    public function testAProgramRunsFromItsRunfilesOnly(): void
    {
        $binary = (string) getenv("PRINT_BIN");
        $output = tmpfile();
        $this->assertIsResource($output);
        $process = proc_open([$binary], [1 => $output, 2 => $output], $pipes);
        $this->assertIsResource($process);
        $code = proc_close($process);
        rewind($output);
        $this->assertSame(
            [0, "program\n"],
            [$code, stream_get_contents($output)],
        );
        $this->assertFileDoesNotExist(
            dirname(__DIR__) . "/" . basename($binary),
        );
    }
}
