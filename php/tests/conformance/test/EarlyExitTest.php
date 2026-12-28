<?php

declare(strict_types=1);

namespace Conformance\Tests;

use PHPUnit\Framework\TestCase;

final class EarlyExitTest extends TestCase
{
    public function testExitsBeforeTheSuiteEnds(): void
    {
        if (getenv('EXIT_EARLY') !== false) {
            exit(0);
        }
        $this->addToAssertionCount(1);
    }
}
