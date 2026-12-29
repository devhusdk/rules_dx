<?php

test("adds", function (int $number): void {
    expect($number + two())->toBeGreaterThan(2);
})->with("numbers");
