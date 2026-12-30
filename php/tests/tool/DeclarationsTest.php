<?php

declare(strict_types=1);

namespace Dx\Tests\Tool;

use Bazel\Runfiles\Runfiles;
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;

final class DeclarationsTest extends TestCase
{
    public static function setUpBeforeClass(): void
    {
        $script = Runfiles::create()->rlocation(
            "_main/php/private/declarations.php",
        );
        require_once (string) $script;
    }

    /** @return array<string, array{string, string}> */
    public static function sources(): array
    {
        $trait = 'trait T { function a() { return "{$this->b}"; } }';
        $varargs = 'function v() { return \func_get_args(); }';
        $defines = 'function d() { define("X", 1); }';
        $nested = "function n() { function inner() { return 1; } }";
        $migration =
            'class M extends Migration { function up() { $this->a(); } }';
        $casts = "class C { protected function casts(): array { return []; } }";
        $batched = 'function h() { return $this->batch()->cancelled(); }';
        return [
            "function" => [
                'function f(int $a): int { return $a; }',
                'function f(int $a): int {}',
            ],
            "method and closure" => [
                'class C { public function &a() { return function () use ($x): int { return 1; }; } }',
                "class C { public function &a() {} }",
            ],
            "interpolation braces" => [
                'function f($a) { return "{$a}" . "${a}"; } function g() {}',
                'function f($a) {} function g() {}',
            ],
            "anonymous class in a body" => [
                "function f() { return new class {}; }",
                "function f() {}",
            ],
            "abstract method" => [
                "interface I { function a(): void; }",
                "interface I { function a(): void; }",
            ],
            "imported function" => [
                "use function a\b; use a\{function c, const D}; class C { const E = 1; }",
                "use function a\b; use a\{function c, const D}; class C { const E = 1; }",
            ],
            "promoted properties" => [
                'class C { function __construct(public readonly int $a = 1) { f(); } }',
                'class C { function __construct(public readonly int $a = 1) {} }',
            ],
            "trait" => [$trait, $trait],
            "variadic by call" => [$varargs, $varargs],
            "define in a body" => [$defines, $defines],
            "declaration in a body" => [$nested, $nested],
            "migration" => [$migration, $migration],
            "casts method" => [$casts, $casts],
            "cancellation check" => [$batched, $batched],
            "unclosed body" => ["function f() { if (", "function f() { if ("],
        ];
    }

    #[DataProvider("sources")]
    public function testKeepsWhatOtherFilesRead(
        string $source,
        string $declarations,
    ): void {
        self::assertSame(
            "<?php " . $declarations,
            \declarationsOf("<?php " . $source),
        );
    }
}
