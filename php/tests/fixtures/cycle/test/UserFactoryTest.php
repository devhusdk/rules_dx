<?php

declare(strict_types=1);

namespace Dx\Cycle\Test;

use Dx\Cycle\Factories\UserFactory;
use PHPUnit\Framework\TestCase;

final class UserFactoryTest extends TestCase
{
    public function testMakesTheModelThatNamesTheFactoryBack(): void
    {
        $this->assertSame("ada", (new UserFactory())->make()->name);
    }
}
