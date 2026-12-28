<?php

namespace Acme\Tests;

use Acme\Test\AcmeTestCase;

final class HelperTest extends AcmeTestCase
{
    public function testHelper(): void
    {
        self::assertSame("x", (new \Acme\Tester())->name());
        self::assertFalse((new \Acme\Page())->hasLog());
        self::assertSame("y", \Acme\tested());
    }
}

namespace Acme;

final class Tester
{
    public function name(): string
    {
        return "x";
    }
}

function tested(): string
{
    return "y";
}
