<?php

namespace Slim\Tests\Unit;

final class EmulativeTest extends LexerTest
{
    protected function source(): string
    {
        return implode(' ', ['a', 'b']);
    }
}
