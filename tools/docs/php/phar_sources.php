<?php

declare(strict_types=1);

function copy_sources(string $from, string $to): int
{
    $names = scandir($from);
    if ($names === false) {
        throw new RuntimeException("cannot list $from");
    }
    $copied = 0;
    foreach (array_diff($names, [".", ".."]) as $name) {
        $source = $from . "/" . $name;
        $target = $to . "/" . $name;
        if (is_dir($source)) {
            $copied += copy_sources($source, $target);
        } elseif (str_ends_with($name, ".php")) {
            if (!is_dir($to) && !mkdir($to, 0777, true)) {
                throw new RuntimeException("cannot create $to");
            }
            if (!copy($source, $target)) {
                throw new RuntimeException("cannot copy $source");
            }
            ++$copied;
        }
    }
    return $copied;
}

$argv ??= [];
if (count($argv) !== 4) {
    fwrite(STDERR, "usage: phar_sources.php PHAR DIRECTORY OUT\n");
    exit(1);
}
[, $phar, $directory, $out] = $argv;
if (copy_sources("phar://$phar/$directory", $out) === 0) {
    fwrite(STDERR, "phar_sources: $phar has no PHP files in $directory\n");
    exit(1);
}
