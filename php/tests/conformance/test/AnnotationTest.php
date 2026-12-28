<?php

declare(strict_types=1);

namespace Conformance\Tests;

use PHPUnit\Framework\TestCase;

final class AnnotationTest extends TestCase
{
    /**
     * @dataProvider words
     */
    public function testReadsItsData(string $word): void
    {
        $this->assertSame("one", $word);
    }

    /** @return list<array{string}> */
    public static function words(): array
    {
        return [["one"]];
    }
}
