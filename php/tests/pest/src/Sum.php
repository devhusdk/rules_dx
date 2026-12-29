<?php

declare(strict_types=1);

namespace PestFixture;

final class Sum
{
    public static function of(int $left, int $right): int
    {
        return $left + $right;
    }
}
