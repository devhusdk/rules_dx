<?php

declare(strict_types=1);

require __DIR__ . "/../../../autoload.php";

echo interface_exists(\Psr\Http\Message\RequestInterface::class)
    ? "loaded"
    : "missing";
