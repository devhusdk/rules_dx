<?php

declare(strict_types=1);

$loader = require dirname(__DIR__) . "/vendor/autoload.php";

putenv("CONFORMANCE_LOADER=" . get_debug_type($loader));
