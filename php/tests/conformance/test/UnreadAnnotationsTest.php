<?php

declare(strict_types=1);

namespace Conformance\Tests;

use PHPUnit\Framework\TestCase;

final class UnreadAnnotationsTest extends TestCase
{
    /** @test */
    public function itIsLost(): void
    {
        $this->fail("PHPUnit read @test");
    }

    /**
     * Checks more after each test.
     *
     * @postCondition
     */
    protected function checkMore(): void
    {
        $this->fail("PHPUnit read @postCondition");
    }

    /** @dataProvider numbers */
    public function testDefault(int $number = 1): void
    {
        $this->assertSame(1, $number);
    }

    /** @return list<array{int}> */
    public static function numbers(): array
    {
        return [[1], [2]];
    }
}
