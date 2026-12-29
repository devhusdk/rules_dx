<?php

declare(strict_types=1);

namespace Conformance\Tests;

use Composer\Autoload\ClassLoader;
use PHPUnit\Framework\TestCase;
use ReflectionClass;

final class BootstrapTest extends TestCase
{
    public function testTheBootstrapGetsTheLoaderOfTheTest(): void
    {
        $this->assertSame(
            "Composer\\Autoload\\ClassLoader",
            getenv("CONFORMANCE_LOADER"),
        );
    }

    public function testACopyOfTheAutoloaderReturnsTheRunningLoader(): void
    {
        $composer = dirname(
            (string) (new ReflectionClass(ClassLoader::class))->getFileName(),
        );
        $copy = getenv("TEST_TMPDIR") . "/copy/vendor";
        mkdir($copy . "/composer", 0777, true);
        copy(dirname($composer) . "/autoload.php", $copy . "/autoload.php");
        foreach (glob($composer . "/*.php") ?: [] as $file) {
            copy($file, $copy . "/composer/" . basename($file));
        }
        $this->assertSame(
            require dirname($composer) . "/autoload.php",
            require $copy . "/autoload.php",
        );
    }
}
