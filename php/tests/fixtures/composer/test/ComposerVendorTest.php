<?php

declare(strict_types=1);

use Composer\InstalledVersions;
use Composer\Semver\Semver;
use PHPUnit\Framework\TestCase;

final class ComposerVendorTest extends TestCase
{
    public function testAPackageOfTheVendorComposerLoads(): void
    {
        self::assertTrue(Semver::satisfies("1.2.3", "^1.0"));
        self::assertTrue(InstalledVersions::isInstalled("composer/semver"));
    }
}
