<?php

declare(strict_types=1);

namespace Conformance\Tests;

use PHPUnit\Framework\TestCase;

final class FilterTest extends TestCase
{
    public function testKept(): void
    {
        $this->addToAssertionCount(1);
    }

    public function testFilteredOut(): void
    {
        $this->fail("the test filter was not applied");
    }
}
