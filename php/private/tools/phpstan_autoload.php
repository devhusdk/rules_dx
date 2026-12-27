<?php

declare(strict_types=1);

spl_autoload_register(static function (string $class): void {
    $roots = [
        "TomasVotruba\\UnusedPublic\\" => __DIR__ . "/unused-public/src/",
        "Webmozart\\Assert\\" => __DIR__ . "/assert/src/",
        "PHPStan\\Rules\\Deprecations\\" =>
            __DIR__ .
            "/../../vendor/phpstan/phpstan-deprecation-rules/src/Rules/Deprecations/",
        "PHPStan\\DependencyInjection\\" =>
            __DIR__ .
            "/../../vendor/phpstan/phpstan-deprecation-rules/src/DependencyInjection/",
        "PHPStan\\Rules\\" =>
            __DIR__ . "/../../vendor/phpstan/phpstan-strict-rules/src/Rules/",
    ];
    foreach ($roots as $prefix => $dir) {
        if (strncmp($class, $prefix, strlen($prefix)) === 0) {
            $file =
                $dir .
                str_replace("\\", "/", substr($class, strlen($prefix))) .
                ".php";
            if (is_file($file)) {
                require $file;
            }
            return;
        }
    }
});

$phars = is_dir(__DIR__ . "/phars") ? scandir(__DIR__ . "/phars") : [];
foreach ($phars ?: [] as $name) {
    if (!str_ends_with($name, ".phar")) {
        continue;
    }
    $phar = __DIR__ . "/phars/" . $name;
    $autoload = "phar://" . $phar . "/vendor/autoload.php";
    require_once is_file($autoload) ? $autoload : $phar;
}
