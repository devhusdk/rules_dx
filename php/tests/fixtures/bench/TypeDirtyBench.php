<?php

declare(strict_types=1);

use PhpBench\Attributes\Revs;

final class TypeDirtyBench
{
    #[Revs(50)]
    public function benchLength(): int
    {
        return strlen(5);
    }
}
