<?php

namespace Slim\Tests\Unit;

use Slim\App;
use function Slim\Tests\answer;

final class AppTest extends AbstractAppTest
{
    public function testApp(): void
    {
        $this->assertInstanceOf(App::class, $this->app());
        $this->assertSame(42, answer());
    }
}
