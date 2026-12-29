<?php
declare(strict_types=1);

/** @return list<string> */
function builtin_names(): array
{
    $names = [];
    foreach (
        [
            get_declared_classes(),
            get_declared_interfaces(),
            get_declared_traits(),
        ]
        as $group
    ) {
        foreach ($group as $class) {
            if ((new ReflectionClass($class))->isInternal()) {
                $names[strtolower($class)] = true;
            }
        }
    }
    foreach (get_defined_functions()["internal"] as $fn) {
        $names[strtolower($fn)] = true;
    }
    foreach (get_defined_constants(true) as $category => $constants) {
        if ($category === "user") {
            continue;
        }
        foreach (array_keys($constants) as $constant) {
            $names[strtolower($constant)] = true;
        }
    }
    $names = array_keys($names);
    sort($names, SORT_STRING);
    return $names;
}

$argv ??= [];
$want = builtin_names();
if (count($argv) > 2 && in_array($argv[1], ["--check", "--merge"], true)) {
    $lines = file($argv[2], FILE_IGNORE_NEW_LINES | FILE_SKIP_EMPTY_LINES);
    if ($lines === false) {
        fwrite(STDERR, "read {$argv[2]} failed\n");
        exit(1);
    }
    if ($argv[1] === "--merge") {
        $names = array_unique(array_merge($lines, $want));
        sort($names, SORT_STRING);
        if (
            file_put_contents($argv[2], implode("\n", $names) . "\n") === false
        ) {
            fwrite(STDERR, "write {$argv[2]} failed\n");
            exit(1);
        }
        exit(0);
    }
    $missing = array_diff($want, $lines);
    if ($missing === []) {
        exit(0);
    }
    fwrite(
        STDERR,
        "builtins.txt lacks builtins of PHP " .
            PHP_VERSION .
            " on " .
            PHP_OS_FAMILY .
            "; it lists the builtins of every host, add these with: bazel run //gazelle/php:builtins_dump -- --merge \"\$PWD/gazelle/php/builtins.txt\"\n",
    );
    foreach ($missing as $name) {
        fwrite(STDERR, "missing: {$name}\n");
    }
    exit(1);
}
foreach ($want as $name) {
    echo $name, "\n";
}
