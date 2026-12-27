<?php

declare(strict_types=1);

namespace Conformance\Tests;

use PHPUnit\Framework\TestCase;

final class IssueTest extends TestCase
{
    public function testCase(): void
    {
        $issue = getenv("PHP_TEST_ISSUE");
        $this->assertIsString($issue);
        match ($issue) {
            "deprecation" => trigger_error(
                "php test deprecation",
                E_USER_DEPRECATED,
            ),
            "notice" => trigger_error("php test notice", E_USER_NOTICE),
            "output" => print "php test output",
            "warning" => trigger_error("php test warning", E_USER_WARNING),
            default => $this->fail("unknown issue " . $issue),
        };
    }
}
