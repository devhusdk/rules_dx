<?php

declare(strict_types=1);

use PhpBench\Attributes\Assert;
use PhpBench\Attributes\Iterations;
use PhpBench\Attributes\Revs;
use PhpBench\Attributes\Warmup;

final class SumBench
{
    private static int $runs = 0;

    #[Revs(50), Iterations(3)]
    public function benchSumLoop(): int
    {
        $total = 0;
        for ($i = 1; $i <= 1000; $i++) {
            $total += $i;
        }

        return $total;
    }

    #[Revs(50), Iterations(3)]
    public function benchArraySum(): int
    {
        return array_sum(range(1, 1000));
    }

    #[Revs(50)]
    #[Iterations(3)]
    #[Warmup(3)]
    #[Assert("mode(variant.time.avg) < 10 seconds")]
    public function benchCountsItsRuns(): void
    {
        self::$runs++;
        if (self::$runs > 2 && getenv("DX_BENCH") !== "1") {
            throw new LogicException("measured without DX_BENCH");
        }
    }
}
