<?php

declare(strict_types=1);

namespace Demo\Tests;

use Demo\Greet;
use PHPUnit\Framework\TestCase;

/**
 * Checks Greet.
 */
final class GreetTest extends TestCase
{
    public function testGreetsByName(): void
    {
        self::assertSame('hello world', Greet::greet('world'));
    }
}
