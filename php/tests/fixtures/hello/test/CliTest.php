<?php

declare(strict_types=1);

namespace Hello\Tests;

use PHPUnit\Framework\TestCase;

final class CliTest extends TestCase
{
    public function testHelloPrintsTheGreetingAndThePrecision(): void
    {
        $output = tmpfile();
        $this->assertIsResource($output);
        $process = proc_open(
            [$this->env("HELLO_BIN"), $this->env("NAME_RLOCATION")],
            [1 => $output, 2 => $output],
            $pipes,
        );
        $this->assertIsResource($process);
        $code = proc_close($process);
        rewind($output);
        $out = (string) stream_get_contents($output);
        $this->assertSame(0, $code, $out);
        $this->assertSame(
            "Hello, WORLD!\nprecision=7",
            rtrim(str_replace("\r\n", "\n", $out), "\n"),
        );
    }

    public function testAProgramWithoutAnExtensionRuns(): void
    {
        $output = tmpfile();
        $this->assertIsResource($output);
        $process = proc_open(
            [$this->env("GREET_BIN")],
            [1 => $output, 2 => $output],
            $pipes,
        );
        $this->assertIsResource($process);
        $code = proc_close($process);
        rewind($output);
        $out = (string) stream_get_contents($output);
        $this->assertSame(0, $code, $out);
        $this->assertSame("Hello, BIN!", rtrim($out, "\r\n"));
    }

    public function testTheAutoloadTreeIsReproducible(): void
    {
        $this->assertSame(
            $this->files($this->env("TREE_A")),
            $this->files($this->env("TREE_B")),
        );
    }

    private function env(string $name): string
    {
        $value = getenv($name);
        $this->assertIsString($value, $name . " is not set");

        return $value;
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
