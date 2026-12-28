<?php

declare(strict_types=1);

use PHPUnit\Framework\TestCase;

final class CliTest extends TestCase
{
    public function testTheMainBinaryLoadsTheRequireEdge(): void
    {
        [$code, $out] = $this->execute("MAIN_BIN");
        $this->assertSame(0, $code, $out);
        $this->assertSame(
            "RequestFactoryInterface=loaded deprecation=files",
            rtrim($out, "\r\n"),
        );
    }

    public function testAClassOutsideDepsDoesNotLoad(): void
    {
        [$code, $out] = $this->execute("MISSING_BIN");
        $this->assertNotSame(
            0,
            $code,
            "a class of a package outside deps must not load: " . $out,
        );
        $this->assertStringContainsString(
            "Psr\Http\Message\RequestInterface",
            $out,
        );
    }

    public function testTheAutoloadTreeIsReproducible(): void
    {
        $this->assertSame(
            $this->files((string) getenv("TREE_A")),
            $this->files((string) getenv("TREE_B")),
        );
    }

    public function testAPackageScriptLoadsTheProgramItStartsFrom(): void
    {
        $packages = array_values(
            array_filter(
                explode(" ", (string) getenv("TREE_A")),
                static fn(string $output): bool => str_ends_with(
                    $output,
                    "/vendor/dx/cli",
                ),
            ),
        );
        $this->assertCount(1, $packages);
        $this->assertSame(
            [0, "loaded"],
            $this->start([PHP_BINARY, "-n", $packages[0] . "/bin/cli.php"]),
        );
    }

    public function testTheSharedAutoloaderNeedsAProgram(): void
    {
        [$code, $out] = $this->start([
            PHP_BINARY,
            "-n",
            (string) getenv("SHARED_AUTOLOAD"),
        ]);
        $this->assertNotSame(0, $code, $out);
        $this->assertStringContainsString(
            "No Composer autoloader is running.",
            $out,
        );
    }

    public function testAMissingExtensionNamesThePackageAndANextStep(): void
    {
        $marker = $this->marker();
        [$code, $out] = $this->checkExtensions($marker, "JSON", "dx_a", "dx_b");
        $this->assertSame(1, $code, $out);
        $this->assertFileDoesNotExist($marker);
        $this->assertStringContainsString("acme/store", $out);
        $this->assertStringContainsString("dx_a, dx_b", $out);
        $this->assertStringNotContainsString("JSON", $out);
        $this->assertStringContainsString("gazelle:dx_ignore_import php", $out);
    }

    public function testAPackageWhoseExtensionsAreThereBuilds(): void
    {
        $marker = $this->marker();
        $this->assertSame(
            [0, ""],
            $this->checkExtensions($marker, "JSON", "phar"),
        );
        $this->assertFileExists($marker);
    }

    private function marker(): string
    {
        return getenv("TEST_TMPDIR") . "/" . $this->name() . ".ok";
    }

    /** @return array{int, string} */
    private function checkExtensions(string $marker, string ...$names): array
    {
        return $this->start([
            PHP_BINARY,
            "-n",
            (string) getenv("TOOL"),
            "extensions",
            $marker,
            "acme/store",
            ...array_values($names),
        ]);
    }

    /** @return array{int, string} */
    private function execute(string $variable): array
    {
        $binary = getenv($variable);
        $this->assertIsString($binary, $variable . " is not set");

        return $this->start([$binary]);
    }

    /**
     * @param non-empty-list<string> $command
     * @return array{int, string}
     */
    private function start(array $command): array
    {
        $output = tmpfile();
        $this->assertIsResource($output);
        $process = proc_open($command, [1 => $output, 2 => $output], $pipes);
        $this->assertIsResource($process);
        $code = proc_close($process);
        rewind($output);

        return [$code, (string) stream_get_contents($output)];
    }

    /** @return array<string, string> path below the autoload root => content hash */
    private function files(string $outputs): array
    {
        $found = [];
        foreach (explode(" ", $outputs) as $output) {
            foreach ($this->filesBelow($output) as $path) {
                $hash = hash_file("sha256", $path);
                $this->assertIsString($hash, $path . " is not readable");
                $found[explode(".php/", $path, 2)[1]] = $hash;
            }
        }
        ksort($found);
        $this->assertNotSame([], $found);

        return $found;
    }

    /** @return list<string> */
    private function filesBelow(string $output): array
    {
        if (is_file($output)) {
            return [$output];
        }
        $found = [];
        $iterator = new \RecursiveIteratorIterator(
            new \RecursiveDirectoryIterator(
                $output,
                \FilesystemIterator::SKIP_DOTS,
            ),
        );
        foreach ($iterator as $file) {
            if ($file instanceof \SplFileInfo && $file->isFile()) {
                $found[] = $file->getPathname();
            }
        }

        return $found;
    }
}
