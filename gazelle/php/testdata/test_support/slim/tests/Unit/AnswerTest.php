<?php

namespace Slim\Tests\Unit;

use PHPUnit\Framework\TestCase;

final class AnswerTest extends TestCase
{
    public function testAnswer(): void
    {
        $this->assertSame(42, slim_answer());
    }
}
