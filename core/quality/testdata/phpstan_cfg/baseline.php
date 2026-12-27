<?php

declare(strict_types=1);

return [
    "parameters" => [
        "ignoreErrors" => [
            [
                "message" =>
                    '#^Function Dx\\\\Stan\\\\first\(\) should return int but returns string\.$#',
                "identifier" => "return.type",
                "count" => 1,
                "path" => __DIR__ . "/matrix/phpstan_root.php",
            ],
            [
                "message" =>
                    '#^Function Dx\\\\Stan\\\\other\(\) should return int but returns string\.$#',
                "identifier" => "return.type",
                "count" => 4,
                "path" => __DIR__ . "/matrix/phpstan_elsewhere.php",
            ],
        ],
    ],
];
