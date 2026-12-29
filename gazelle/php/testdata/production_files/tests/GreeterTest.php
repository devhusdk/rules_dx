<?php

namespace Acme\Tests;

use Acme\Greeter;
use PHPUnit\Framework\TestCase;

final class GreeterTest extends TestCase
{
    public function testGreets(): void
    {
        $config = require __DIR__ . "/../config/app.php";
        self::assertSame("hello", $config["greeting"]);
        self::assertSame("HELLO ADA", (new Greeter())->greet("Ada"));
    }
}
