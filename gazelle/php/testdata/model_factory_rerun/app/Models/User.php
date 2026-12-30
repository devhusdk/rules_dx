<?php

namespace App\Models;

use App\Enums\Role;
use Database\Factories\UserFactory;

class User
{
    public Role $role = Role::Admin;

    public static function factory(): UserFactory
    {
        return new UserFactory();
    }
}
