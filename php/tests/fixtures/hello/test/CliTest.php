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
