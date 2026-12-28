<?php

declare(strict_types=1);

namespace Symfony\Component\Runtime;

final class SymfonyRuntime
{
    /** @param array<string, mixed> $options */
    public function __construct(private readonly array $options) {}

    /** @param \Closure(array<string, mixed>, mixed): int $app */
    public function run(\Closure $app): int
    {
        return $app($this->options, $_SERVER["argv"] ?? []);
    }
}
