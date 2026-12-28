<?php

declare(strict_types=1);

namespace Conformance\Tests;

use PHPUnit\Framework\Attributes\Before;
use PHPUnit\Framework\Attributes\DataProviderExternal;
use PHPUnit\Framework\Attributes\Test;
use PHPUnit\Framework\TestCase;

final class ReadAnnotationsTest extends TestCase
{
    private int $start = 0;

    /** @before */
    #[Before]
    protected function prepare(): void
    {
        $this->start = 1;
    }

    /** @test */
    #[Test]
    public function itRuns(): void
    {
        $this->assertSame(1, $this->start);
    }

    /** @test */
    public function testRunsByItsName(): void
    {
        $this->assertSame(1, $this->start);
    }

    /** @dataProvider numbers */
    #[DataProviderExternal(self::class, "numbers")]
    public function testNumber(int $number = 0): void
    {
        $this->assertGreaterThan(0, $number);
    }

    /**
     * Gives the numbers to every method that has @test in its docblock.
     *
     * @testdox is another annotation, and "@test" is only a word here.
     *
     * @return list<array{int}>
     */
    public static function numbers(): array
    {
        return [[1], [2]];
    }
}
