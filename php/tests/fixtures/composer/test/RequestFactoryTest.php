<?php

declare(strict_types=1);

use Composer\InstalledVersions;
use Fixture\RequestFactory;
use PHPUnit\Framework\TestCase;
use Psr\Http\Message\RequestFactoryInterface;

final class RequestFactoryTest extends TestCase
{
    public function testImplementsThePsrInterface(): void
    {
        $this->assertInstanceOf(
            RequestFactoryInterface::class,
            new RequestFactory(),
        );
    }

    public function testRequireEdgeAndFilesAutoload(): void
    {
        $this->assertSame(
            "RequestFactoryInterface=loaded deprecation=files",
            RequestFactory::describe(),
        );
    }

    public function testInstalledVersionsListsTheLockedPackages(): void
    {
        $this->assertTrue(InstalledVersions::isInstalled("psr/http-factory"));
        $this->assertFalse(InstalledVersions::isInstalled("psr/log"));
        $this->assertSame(
            ["1.1.0", "1.1.0.0"],
            [
                InstalledVersions::getPrettyVersion("psr/http-factory"),
                InstalledVersions::getVersion("psr/http-factory"),
            ],
        );
        $this->assertFileExists(
            InstalledVersions::getInstallPath("psr/http-factory") .
                "/src/RequestFactoryInterface.php",
        );
    }

    public function testTheSharedPackagesReturnTheRunningAutoloader(): void
    {
        $package = InstalledVersions::getInstallPath("psr/http-factory");
        $this->assertIsString($package);
        $this->assertSame(
            require dirname($package, 2) . "/autoload.php",
            require realpath($package) . "/../../autoload.php",
        );
    }

    public function testInstalledVersionsListsReplacedAndProvidedPackages(): void
    {
        $this->assertSame(
            ["1.0.0", "2.0"],
            [
                InstalledVersions::getVersionRanges("dx/old-package"),
                InstalledVersions::getVersionRanges("dx/api"),
            ],
        );
        $this->assertFalse(InstalledVersions::isInstalled("ext-ctype"));
    }
}
