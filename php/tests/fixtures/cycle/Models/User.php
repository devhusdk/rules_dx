<?php

declare(strict_types=1);

namespace Dx\Cycle\Models;

use Dx\Cycle\Factories\UserFactory;

final class User
{
    public string $name = "ada";

    public static function factory(): UserFactory
    {
        return new UserFactory();
    }
}
