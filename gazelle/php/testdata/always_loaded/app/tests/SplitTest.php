<?php

namespace Acme\Tests;

use Acme\Test\AcmeTestCase;

final class SplitTest extends AcmeTestCase
{
    public function testSplit(): void
    {
        self::assertSame("z", (new \Acme\Split\Part())->name());
    }
}
