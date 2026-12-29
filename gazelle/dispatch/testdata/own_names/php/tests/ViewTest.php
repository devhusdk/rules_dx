<?php

declare(strict_types=1);

namespace Page;

use PHPUnit\Framework\TestCase;

final class ViewTest extends TestCase
{
    public function testTitle(): void
    {
        self::assertSame("demo", View::TITLE);
    }
}
