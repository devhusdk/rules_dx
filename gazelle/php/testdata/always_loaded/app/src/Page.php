<?php

namespace Acme;

use Composer\InstalledVersions;
use Dom\HTMLDocument;
use Pdo\Mysql;

final class Page
{
    public function open(string $html): HTMLDocument
    {
        return HTMLDocument::createFromString($html);
    }

    public function option(): int
    {
        return Mysql::ATTR_INIT_COMMAND;
    }

    public function hasLog(): bool
    {
        return InstalledVersions::isInstalled("psr/log");
    }
}
