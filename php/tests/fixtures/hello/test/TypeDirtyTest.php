<?php

declare(strict_types=1);

namespace Hello\Tests;

use PHPUnit\Framework\TestCase;

final class TypeDirtyTest extends TestCase
{
    public function testLength(): void
    {
        $this->assertSame(1, strlen(5));
    }
}
