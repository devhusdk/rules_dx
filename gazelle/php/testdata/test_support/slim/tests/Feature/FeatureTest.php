<?php

namespace Slim\Tests\Feature;

use PHPUnit\Framework\TestCase;

final class FeatureTest extends TestCase
{
    public function testAnswer(): void
    {
        $this->assertSame(42, slim_answer());
    }
}
