<?php

declare(strict_types=1);

use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;
use Symfony\Component\Runtime\SymfonyRuntime;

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

    /** @return iterable<string, array{list<string>, list<string>}> */
    public static function conflictingData(): iterable
    {
        yield "two data files" => [
            ["--data", "one", "a.txt", "--data", "two", "a.txt"],
            ["two different files for a.txt", "/one", "/two"],
        ];
        yield "a source and a data file" => [
            ["--data", "two", "a.php", "--src", "one", "a.php"],
            ["two different files for a.php", "/one", "/two"],
        ];
        yield "a data file that is not there" => [
            ["--data", "one", "a.txt", "--data", "none", "a.txt"],
            ["cannot read", "/none"],
        ];
        yield "a folder" => [
            ["--data", ".", "templates"],
            ["templates in data is a folder", "glob()"],
        ];
    }

    /**
     * @param list<string> $arguments
     * @param list<string> $messages
     */
    #[DataProvider("conflictingData")]
    public function testDataThatCannotBeStagedFails(
        array $arguments,
        array $messages,
    ): void {
        [$code, $out] = $this->autoload($arguments);
        $this->assertSame(1, $code, $out);
        foreach ($messages as $message) {
            $this->assertStringContainsString($message, $out);
        }
    }

    public function testAComposerJsonInDataReplacesTheGeneratedOne(): void
    {
        [$code, $out, $tree] = $this->autoload([
            ...["--src", "class", "src/Staged.php"],
            ...["--data", "one", "composer.json"],
            ...["--data", "same", "composer.json"],
        ]);
        $this->assertSame(0, $code, $out);
        $this->assertStringEqualsFile($tree . "/composer.json", "one");
        $this->assertSame(
            [0, "Staged"],
            $this->start([
                PHP_BINARY,
                "-n",
                "-r",
                'require $argv[1] . "/vendor/autoload.php"; echo Staged::class, class_exists("Staged") ? "" : " is missing";',
                "--",
                $tree,
            ]),
        );
    }

    public function testAProgramWithASymfonyRuntimeRunsItsApp(): void
    {
        $binary = (string) getenv("CONSOLE_BIN");
        [$code, $out] = $this->start([$binary, "about", "--all"]);
        $this->assertSame(3, $code, $out);
        $this->assertStringContainsString("console_upstream.php", $out);
        $this->assertStringContainsString('["about","--all"]', $out);
    }

    public function testATestStartsAScriptWithASymfonyRuntime(): void
    {
        [$code, $out] = $this->start([
            PHP_BINARY,
            "-n",
            dirname(__DIR__) . "/bin/console",
            "about",
        ]);
        $this->assertSame(3, $code, $out);
        $this->assertStringContainsString("cli_test_upstream.php", $out);
        $this->assertStringContainsString(
            (string) json_encode(SymfonyRuntime::class),
            $out,
        );
    }

    /** @return iterable<string, array{string, list<string>, int, string}> */
    public static function runtimes(): iterable
    {
        yield "no composer.json in data" => ["", [], 3, "Symfony <tree>"];
        yield "a class, an option and a project folder" => [
            '{"class": "Custom", "greeting": "it\'s", "project_dir": "app"}',
            [],
            3,
            "Custom <tree>/app/ it's",
        ];
        yield "a template" => [
            '{"autoload_template": "app/runtime.template"}',
            ["--data", "template", "app/runtime.template"],
            0,
            "template <tree>",
        ];
        yield "a runtime script in data" => [
            '{"class": "Custom"}',
            ["--data", "own", "vendor/autoload_runtime.php"],
            0,
            "own",
        ];
    }

    /** @param list<string> $arguments */
    #[DataProvider("runtimes")]
    public function testTheSymfonyRuntimeFollowsComposerJson(
        string $options,
        array $arguments,
        int $exit,
        string $output,
    ): void {
        [$code, $out, $tree] = $this->runtime($options, $arguments);
        $this->assertSame(0, $code, $out);
        [$code, $out] = $this->startRuntime($tree);
        $this->assertSame(
            [$exit, $output],
            [$code, str_replace((string) realpath($tree), "<tree>", $out)],
        );
    }

    public function testAProgramWhoseRuntimeIsOffFails(): void
    {
        [$code, $out, $tree] = $this->runtime("false", []);
        $this->assertSame(0, $code, $out);
        [$code, $out] = $this->startRuntime($tree);
        $this->assertSame(255, $code, $out);
        $this->assertStringContainsString("extra.runtime", $out);
    }

    /** @return iterable<string, array{string, string}> */
    public static function wrongRuntimes(): iterable
    {
        yield "a template outside data" => [
            '{"autoload_template": "none.template"}',
            "none.template, which is not in data",
        ];
        yield "a project folder without files" => [
            '{"project_dir": "none"}',
            "extra.runtime.project_dir",
        ];
        yield "a project folder outside the program" => [
            '{"project_dir": ".."}',
            "extra.runtime.project_dir",
        ];
        yield "a class that is not text" => [
            '{"class": 1}',
            "extra.runtime.class",
        ];
        yield "no object" => ["1", "extra.runtime in composer.json"];
        yield "no JSON" => ["{", "is not a JSON object"];
    }

    #[DataProvider("wrongRuntimes")]
    public function testAWrongSymfonyRuntimeFailsTheBuild(
        string $options,
        string $message,
    ): void {
        [$code, $out] = $this->runtime($options, []);
        $this->assertSame(1, $code, $out);
        $this->assertStringContainsString($message, $out);
    }

    /**
     * @param list<string> $arguments
     * @return array{int, string, string}
     */
    private function runtime(string $options, array $arguments): array
    {
        $dir = getenv("TEST_TMPDIR") . "/runtime";
        if (!is_dir($dir)) {
            mkdir($dir);
        }
        $package = dirname(__DIR__, 5) . "/vendor/symfony/runtime";
        $template = $package . "/Internal/autoload_runtime.template";
        file_put_contents(
            $dir . "/package.json",
            '{"name": "symfony/runtime", "version": "1.0.0"}',
        );

        return $this->autoload(
            [
                ...["--package", $dir . "/package.json", $package],
                ...["--package-file", $template],
                ...["--src", "runtimes", "app/runtimes.php"],
                ...["--src", "script", "app/script.php"],
                ...$options === "" ? [] : ["--data", "json", "composer.json"],
                ...$arguments,
            ],
            [
                "json" => '{"extra": {"runtime": ' . $options . "}}",
                "own" => '<?php echo "own"; exit;',
                "runtimes" => <<<'PHP'
                <?php
                namespace Symfony\Component\Runtime {
                    class SymfonyRuntime {
                        public const NAME = "Symfony";
                        public function __construct(private array $options) {}
                        public function run(\Closure $app): int {
                            echo static::NAME, " ";
                            return $app($this->options);
                        }
                    }
                }
                namespace {
                    class Custom extends Symfony\Component\Runtime\SymfonyRuntime {
                        public const NAME = "Custom";
                    }
                }
                PHP
                ,
                "script" => <<<'PHP'
                <?php
                require dirname(__DIR__) . "/vendor/autoload_runtime.php";
                return static function (array $options): int {
                    echo implode(" ", array_reverse($options));
                    return 3;
                };
                PHP
                ,
                "template" => '<?php echo "template ", %project_dir%; exit;',
            ],
        );
    }

    /** @return array{int, string} */
    private function startRuntime(string $tree): array
    {
        return $this->start([
            PHP_BINARY,
            "-n",
            "-d",
            "auto_prepend_file=" . $tree . "/vendor/autoload_prepend.php",
            $tree . "/app/script.php",
        ]);
    }

    /**
     * @param list<string> $arguments
     * @param array<string, string> $files
     * @return array{int, string, string}
     */
    private function autoload(array $arguments, array $files = []): array
    {
        $dir =
            getenv("TEST_TMPDIR") .
            "/" .
            hash("sha256", $this->nameWithDataSet());
        mkdir($dir);
        file_put_contents($dir . "/one", "one");
        file_put_contents($dir . "/same", "one");
        file_put_contents($dir . "/two", "two");
        file_put_contents($dir . "/class", "<?php class Staged {}");
        foreach ($files as $name => $text) {
            file_put_contents($dir . "/" . $name, $text);
        }
        foreach ($arguments as $index => $flag) {
            if (in_array($flag, ["--src", "--data"], true)) {
                $arguments[$index + 1] = $dir . "/" . $arguments[$index + 1];
            }
        }
        [$code, $out] = $this->start([
            (string) realpath((string) getenv("PHP")),
            "-n",
            (string) getenv("TOOL"),
            "autoload",
            (string) getenv("COMPOSER_PHAR"),
            $dir . "/tree",
            "Dx_data",
            ...$arguments,
        ]);

        return [$code, $out, $dir . "/tree"];
    }

    private function marker(): string
    {
        return getenv("TEST_TMPDIR") . "/" . $this->name() . ".ok";
    }

    /** @return array{int, string} */
    private function checkExtensions(string $marker, string ...$names): array
    {
        return $this->start([
            (string) realpath((string) getenv("PHP")),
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
