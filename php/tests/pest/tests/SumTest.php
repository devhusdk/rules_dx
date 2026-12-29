<?php

declare(strict_types=1);

use PestFixture\Sum;

mutates(Sum::class);

test("adds with a helper of Pest.php", function (): void {
    expect(Sum::of(1, 1))->toBe(two());
});

describe("sum", function (): void {
    it("adds each row", function (int $left, int $right, int $total): void {
        expect(Sum::of($left, $right))->toBe($total);
    })->with([[1, 2, 3], [2, 3, 5]]);
});

it("leaves the preload of PHPUnit off, as bin/pest does", function (): void {
    expect(defined("PHPUNIT_COMPOSER_INSTALL"))->toBeFalse();
});
