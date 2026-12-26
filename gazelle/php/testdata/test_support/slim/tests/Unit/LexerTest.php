<?php

namespace Slim\Tests\Unit;

use PHPUnit\Framework\TestCase;

class LexerTest extends TestCase
{
    public function testTokens(): void
    {
        $this->assertSame(['a', 'b'], explode(' ', $this->source()));
    }

    protected function source(): string
    {
        return 'a b';
    }
}
