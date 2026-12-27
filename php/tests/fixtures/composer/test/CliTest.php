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

    /** @return array{int, string} */
    private function execute(string $variable): array
    {
        $binary = getenv($variable);
        $this->assertIsString($binary, $variable . " is not set");
        $output = tmpfile();
        $this->assertIsResource($output);
        $process = proc_open([$binary], [1 => $output, 2 => $output], $pipes);
        $this->assertIsResource($process);
        $code = proc_close($process);
        rewind($output);

        return [$code, (string) stream_get_contents($output)];
    }

    /** @return array<string, string> relative path => content hash */
    private function files(string $root): array
    {
        $found = [];
        $iterator = new \RecursiveIteratorIterator(
            new \RecursiveDirectoryIterator(
                $root,
                \FilesystemIterator::SKIP_DOTS,
            ),
        );
        foreach ($iterator as $file) {
            if ($file instanceof \SplFileInfo && $file->isFile()) {
                $path = $file->getPathname();
                $hash = hash_file("sha256", $path);
                $this->assertIsString($hash, $path . " is not readable");
                $found[substr($path, strlen($root) + 1)] = $hash;
            }
        }
        ksort($found);
        $this->assertNotSame([], $found);

        return $found;
    }
}
