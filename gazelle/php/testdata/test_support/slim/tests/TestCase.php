<?php

namespace Slim\Tests;

use PHPUnit\Framework\TestCase as PHPUnitTestCase;
use Slim\App;

abstract class TestCase extends PHPUnitTestCase
{
    protected function app(): App
    {
        return new App();
    }
}
