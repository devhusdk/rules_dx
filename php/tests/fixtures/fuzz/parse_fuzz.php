<?php

declare(strict_types=1);

use Dx\Tests\Fuzz\Parser;

return static function (string $input): void {
    Parser::parse($input);
};
