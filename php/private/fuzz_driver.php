<?php

declare(strict_types=1);

(static function (string ...$argv): never {
    [, $fuzzer, $parser, $interceptor, $getopt, $harness] = $argv;
    $libraries = [
        "PhpFuzzer\\" => dirname($fuzzer),
        "PhpParser\\" => dirname($parser),
        "Nikic\\IncludeInterceptor\\" => dirname($interceptor),
        "GetOpt\\" => dirname($getopt),
    ];
    spl_autoload_register(static function (string $class) use (
        $libraries,
    ): void {
        foreach ($libraries as $prefix => $directory) {
            if (str_starts_with($class, $prefix)) {
                require $directory .
                    "/" .
                    strtr(substr($class, strlen($prefix)), "\\", "/") .
                    ".php";
            }
        }
    });

    $options = [];
    $paths = [];
    foreach (array_slice($argv, 6) as $argument) {
        if (!str_starts_with($argument, "-")) {
            $paths[] = $argument;
            continue;
        }
        [$flag, $value] = array_pad(explode("=", $argument, 2), 2, "");
        match ($flag) {
            "-max_total_time" => array_push(
                $options,
                "--max-total-time",
                $value,
            ),
            "-runs" => array_push($options, "--max-runs", $value),
            "-timeout" => array_push($options, "--timeout", $value),
            "-dict" => array_push(
                $options,
                "--dict",
                (string) realpath($value),
            ),
            "-seed" => mt_srand((int) $value),
            "-artifact_prefix" => chdir($value),
            "-fork" => fwrite(
                STDERR,
                "php_fuzz_test runs one process; --jobs is ignored\n",
            ),
            default => throw new \InvalidArgumentException(
                "php_fuzz_test does not take the flag $flag",
            ),
        };
    }
    if (count($paths) !== 1) {
        throw new \InvalidArgumentException(
            "php_fuzz_test takes one corpus directory or one input to replay",
        );
    }
    $command = is_dir($paths[0]) ? "fuzz" : "run-single";

    $_SERVER["argv"] = [
        $argv[0],
        ...$options,
        "--max-crashes",
        "1",
        $command,
        $harness,
        $paths[0],
    ];
    $class = "PhpFuzzer\\Fuzzer";
    if (!class_exists($class)) {
        throw new \RuntimeException("PHP-Fuzzer is missing from runfiles");
    }
    $command = [new $class(), "handleCliArgs"];
    if (!is_callable($command)) {
        throw new \RuntimeException("PHP-Fuzzer has no command line");
    }
    $status = $command();
    exit(is_int($status) ? $status : 1);
})(...array_values(array_filter((array) $_SERVER["argv"], is_string(...))));
