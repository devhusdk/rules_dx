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

(static function (mixed $argv): void {
    $config = null;
    $flag = null;
    foreach (is_array($argv) ? $argv : [] as $argument) {
        $config ??= $flag === "-c" ? $argument : null;
        $flag = $argument;
    }
    if (!is_string($config)) {
        return;
    }
    $work = dirname($config);
    $unchecked = $work . "/unchecked.neon";
    $settings = "parameters:\n    __validate: false\n";
    if (file_put_contents($unchecked, $settings) !== strlen($settings)) {
        throw new RuntimeException("cannot write " . $unchecked);
    }
    try {
        $container = (new PHPStan\DependencyInjection\ContainerFactory(
            dirname($work),
        ))->create($work . "/unchecked", [$config, $unchecked], []);
    } catch (Exception) {
        return;
    }
    $files = $container->getByType(PHPStan\File\FileHelper::class);
    $root = $files->normalizePath(dirname($work)) . DIRECTORY_SEPARATOR;
    $named = [$container->getParameter("excludePaths")];
    $ignored = $container->getParameter("ignoreErrors");
    foreach (is_array($ignored) ? $ignored : [] as $entry) {
        if (is_array($entry)) {
            $named[] = [$entry["path"] ?? null, $entry["paths"] ?? null];
        }
    }
    array_walk_recursive($named, static function (mixed $path) use (
        $files,
        $root,
    ): void {
        if (
            is_string($path) &&
            str_starts_with($files->normalizePath($path), $root) &&
            strpbrk($path, "*?[]") === false &&
            !file_exists($path)
        ) {
            mkdir($path, 0o777, true);
        }
    });
})($_SERVER["argv"] ?? null);
