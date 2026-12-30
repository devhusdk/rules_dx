<?php

declare(strict_types=1);

namespace Dx\Cycle\Factories;

use Dx\Cycle\Models\User;

final class UserFactory
{
    public function make(): User
    {
        return new User();
    }
}
