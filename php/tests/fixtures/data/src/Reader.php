<?php

declare(strict_types=1);

namespace Fixture\Data;

final class Reader
{
    public static function read(string $path): string
    {
        return rtrim((string) file_get_contents(__DIR__ . "/" . $path));
    }
}
