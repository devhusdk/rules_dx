<?php

declare(strict_types=1);

namespace Dx\Tests\Fuzz;

final class Parser
{
    public static function parse(string $data): int
    {
        if (strlen($data) > 0 && $data[0] === "F") {
            if (strlen($data) > 1 && $data[1] === "U") {
                if (strlen($data) > 2 && $data[2] === "Z") {
                    throw new \Error("planted");
                }
            }
        }

        return strlen($data);
    }
}
