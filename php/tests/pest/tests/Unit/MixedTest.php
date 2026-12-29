<?php

declare(strict_types=1);

test("holds", function (): void {
    expect(two())->toBe(2);
});

test("breaks", function (): void {
    expect(two())->toBe(3);
});
