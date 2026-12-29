<?php

namespace Acme\Tests;

use Acme\Greeter;
use PHPUnit\Framework\TestCase;

final class GreeterTest extends TestCase
{
    public function testGreets(): void
    {
        self::assertSame("HELLO ADA", (new Greeter())->greet("Ada"));
    }
}
