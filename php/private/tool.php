<?php

declare(strict_types=1);

function fail(string $message): never
{
    fwrite(STDERR, $message . "\n");
    exit(1);
}

function hostEnv(): array
{
    $env = [];
    if (DIRECTORY_SEPARATOR === '\\') {
        foreach (['SystemRoot', 'SYSTEMROOT', 'TEMP', 'TMP'] as $name) {
            $value = getenv($name);
            if ($value !== false) {
                $env[$name] = $value;
            }
        }
    }

    return $env;
}

function run(array $command, array $env): array
{
    $pipes = [];
    $null = DIRECTORY_SEPARATOR === '\\' ? 'NUL' : '/dev/null';
    $process = proc_open($command, [0 => ['file', $null, 'r'], 1 => ['pipe', 'w'], 2 => ['redirect', 1]], $pipes, null, $env + hostEnv());
    if ($process === false) {
        fail('cannot start ' . $command[0]);
    }
    $out = stream_get_contents($pipes[1]);
    fclose($pipes[1]);
    return [proc_close($process), $out];
}

function lint(array $args): void
{
    if (count($args) < 2) {
        fail('usage: tool.php lint <marker> <src>...');
    }
    $marker = array_shift($args);
    $errors = [];
    foreach (array_chunk($args, 100) as $srcs) {
        [$code, $output] = run([PHP_BINARY, '-n', '-d', 'display_errors=stderr', '-l', ...$srcs], []);
        if ($code !== 0) {
            $errors[] = trim((string) preg_replace('/^No syntax errors detected in .*\R?/m', '', $output));
        }
    }
    if ($errors !== []) {
        fail(implode("\n", $errors));
    }
    file_put_contents($marker, "ok\n");
}

function mkdirs(string $dir): void
{
    if (!is_dir($dir) && !mkdir($dir, 0o755, true) && !is_dir($dir)) {
        fail('cannot create ' . $dir);
    }
}

function removeTree(string $dir): void
{
    if (!is_dir($dir)) {
        return;
    }
    foreach (scandir($dir) as $entry) {
        if ($entry === '.' || $entry === '..') {
            continue;
        }
        $path = $dir . '/' . $entry;
        is_dir($path) && !is_link($path) ? removeTree($path) : unlink($path);
    }
    rmdir($dir);
}

function packageOwner(string $path, array $roots): ?array
{
    $dir = $path;
    while (($parent = dirname($dir)) !== $dir && $parent !== '.') {
        if (isset($roots[$parent])) {
            return [$roots[$parent], substr($path, strlen($parent) + 1)];
        }
        $dir = $parent;
    }
    return null;
}

function packageFiles(array $paths, array $packages): array
{
    $roots = [];
    $manifests = [];
    foreach ($packages as $name => [, $root, $manifestPath]) {
        $roots[$root] = $name;
        $manifests[$manifestPath] = true;
    }
    $found = array_fill_keys(array_keys($packages), []);
    foreach ($paths as $path) {
        if (isset($manifests[$path])) {
            continue;
        }
        $owner = packageOwner($path, $roots);
        if ($owner === null) {
            fail('package file ' . $path . ' lies under no package root');
        }
        $found[$owner[0]][$owner[1]] = $path;
    }
    foreach (array_keys($found) as $name) {
        ksort($found[$name], SORT_STRING);
    }
    return $found;
}

function checkExtensions(array $manifests): void
{
    $loaded = array_map('strtolower', get_loaded_extensions());
    foreach ($manifests as $name => $manifest) {
        foreach (array_keys($manifest['require'] ?? []) as $requirement) {
            if (str_starts_with($requirement, 'ext-') && !in_array(strtolower(substr($requirement, 4)), $loaded, true)) {
                fail($name . ' requires the PHP extension ' . substr($requirement, 4) . ', which the pinned PHP does not provide');
            }
        }
    }
}

function autoload(array $args): void
{
    if (count($args) < 3) {
        fail('usage: tool.php autoload <composer.phar> <out dir> <suffix> [--src <path> <staged>]... [--file <staged>]... [--package <manifest> <root>]... [--package-file <path>]...');
    }
    [$composer, $out, $suffix] = array_splice($args, 0, 3);
    $staged = [];
    $files = [];
    $packages = [];
    $packagePaths = [];
    while ($args !== []) {
        $flag = array_shift($args);
        if ($flag === '--src' && count($args) >= 2) {
            [$path, $target] = array_splice($args, 0, 2);
            $staged[$target] = $path;
        } elseif ($flag === '--file' && $args !== []) {
            $files[] = array_shift($args);
        } elseif ($flag === '--package' && count($args) >= 2) {
            [$manifestPath, $root] = array_splice($args, 0, 2);
            $manifest = json_decode((string) file_get_contents($manifestPath), true);
            if (!is_array($manifest) || !isset($manifest['name'])) {
                fail('bad package manifest ' . $manifestPath);
            }
            if (isset($packages[$manifest['name']]) && $packages[$manifest['name']][1] !== $root) {
                fail('package ' . $manifest['name'] . ' comes from two repositories: ' . $packages[$manifest['name']][1] . ' and ' . $root);
            }
            $packages[$manifest['name']] = [$manifest, $root, $manifestPath];
        } elseif ($flag === '--package-file' && $args !== []) {
            $packagePaths[] = array_shift($args);
        } else {
            fail('unexpected argument ' . $flag);
        }
    }
    ksort($staged, SORT_STRING);
    ksort($packages, SORT_STRING);
    checkExtensions(array_map(static fn(array $package): array => $package[0], $packages));
    mkdirs($out);
    $installed = [];
    $packageFiles = packageFiles($packagePaths, $packages);
    foreach ($packages as $name => [$manifest]) {
        foreach ($packageFiles[$name] as $rel => $path) {
            mkdirs(dirname($out . '/vendor/' . $name . '/' . $rel));
            if (!copy($path, $out . '/vendor/' . $name . '/' . $rel)) {
                fail('cannot stage ' . $path);
            }
        }
        $manifest['install-path'] = '../' . $name;
        $installed[] = $manifest;
    }
    foreach ($staged as $target => $path) {
        mkdirs(dirname($out . '/' . $target));
        if (!copy($path, $out . '/' . $target)) {
            fail('cannot stage ' . $path);
        }
    }
    $manifest = [
        'name' => 'dx/autoload',
        'version' => '0.0.0',
        'autoload' => ['classmap' => array_keys($staged)],
        'config' => [
            'autoloader-suffix' => $suffix,
            'platform-check' => false,
        ],
    ];
    if ($files !== []) {
        $manifest['autoload']['files'] = array_values(array_unique($files));
    }
    $flags = JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR;
    file_put_contents($out . '/composer.json', json_encode($manifest, $flags) . "\n");
    mkdirs($out . '/vendor/composer');
    file_put_contents($out . '/vendor/composer/installed.json', json_encode(['packages' => $installed, 'dev' => true, 'dev-package-names' => []], $flags) . "\n");
    $home = sys_get_temp_dir() . '/dx-composer-' . bin2hex(random_bytes(8));
    mkdirs($home . '/cache');
    $env = [
        'COMPOSER_ALLOW_SUPERUSER' => '1',
        'COMPOSER_CACHE_DIR' => $home . '/cache',
        'COMPOSER_DISABLE_NETWORK' => '1',
        'COMPOSER_HOME' => $home,
        'COMPOSER_NO_AUDIT' => '1',
        'COMPOSER_NO_INTERACTION' => '1',
        'COMPOSER_ROOT_VERSION' => '0.0.0',
        'HOME' => $home,
        'PATH' => '/nonexistent',
    ];
    [$code, $output] = run([PHP_BINARY, '-n', $composer, 'dump-autoload', '--classmap-authoritative', '--no-scripts', '--no-plugins', '--no-ansi', '--working-dir=' . $out], $env);
    removeTree($home);
    if ($code !== 0) {
        fail("composer dump-autoload failed:\n" . trim($output));
    }
}

function expandParamFile(array $args): array
{
    if (count($args) !== 1 || !str_starts_with($args[0], '@')) {
        return $args;
    }
    $lines = file(substr($args[0], 1), FILE_IGNORE_NEW_LINES);
    if ($lines === false) {
        fail('cannot read ' . substr($args[0], 1));
    }
    return array_map(static fn(string $line): string => rtrim($line, "\r"), $lines);
}

$command = $argv[1] ?? '';
$rest = array_slice($argv, 2);
match ($command) {
    'lint' => lint(expandParamFile($rest)),
    'autoload' => autoload(expandParamFile($rest)),
    default => fail('usage: tool.php lint|autoload ...'),
};
