<?php

declare(strict_types=1);

namespace Conformance\Tests;

use PHPUnit\Framework\TestCase;

final class BootstrapTest extends TestCase
{
    public function testTheBootstrapGetsTheLoaderOfTheTest(): void
    {
        $this->assertSame(
            "Composer\\Autoload\\ClassLoader",
            getenv("CONFORMANCE_LOADER"),
        );
    }
}
