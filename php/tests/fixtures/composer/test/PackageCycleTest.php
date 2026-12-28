<?php

declare(strict_types=1);

use League\Flysystem\Filesystem;
use League\Flysystem\Local\LocalFilesystemAdapter;
use PHPUnit\Framework\TestCase;

final class PackageCycleTest extends TestCase
{
    public function testTwoPackagesThatRequireEachOtherLoad(): void
    {
        $files = new Filesystem(
            new LocalFilesystemAdapter((string) getenv("TEST_TMPDIR")),
        );
        $files->write("cycle/hello.txt", "hello");

        $this->assertSame("hello", $files->read("cycle/hello.txt"));
        $files->deleteDirectory("cycle");
    }
}
