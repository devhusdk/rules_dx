<?php

namespace Database\Factories;

use App\Models\User;

class UserFactory
{
    public function make(): User
    {
        return new User();
    }
}
