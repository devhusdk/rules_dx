<?php

declare(strict_types=1);

return (static function (): mixed {
    $here = strtr(__DIR__, "\\", "/") . "/";
    $loaders = class_exists(\Composer\Autoload\ClassLoader::class, false)
        ? \Composer\Autoload\ClassLoader::getRegisteredLoaders()
        : [];
    foreach ($loaders as $vendor => $loader) {
        $vendor = strtr($vendor, "\\", "/");
        if (
            !str_starts_with($vendor, $here) &&
            !str_starts_with($vendor, "phar://")
        ) {
            return $loader;
        }
    }
    // Why: PHP resolves links in __DIR__ but not in the script name, which still
    // names the vendor folder of the program that links this package.
    $dir = $_SERVER["SCRIPT_FILENAME"] ?? "";
    while (is_string($dir) && ($parent = dirname($dir)) !== $dir) {
        $dir = $parent;
        if (is_file($dir . "/composer/autoload_real.php")) {
            return require $dir . "/autoload.php";
        }
    }
    throw new \RuntimeException(
        "No Composer autoloader is running. " .
            __DIR__ .
            " holds packages that several programs share, so it has no autoloader of its own. " .
            "Start the script from the vendor folder of a php_binary or php_test, or load its vendor/autoload.php first.",
    );
})();
