<?php

declare(strict_types=1);

namespace Conformance\Tests;

use PHPUnit\Framework\TestCase;
use PHPUnit\Runner\Version;

final class HeldVersionTest extends TestCase
{
    public function testRunsTheLockedPhpUnit(): void
    {
        $this->assertSame(
            getenv("PHP_TEST_PHPUNIT"),
            strstr(Version::id(), ".", true),
        );
    }

    public function testMocks(): void
    {
        $counted = $this->createMock(\Countable::class);
        $counted->expects($this->once())->method("count")->willReturn(2);
        $this->assertCount(2, $counted);
    }
}
