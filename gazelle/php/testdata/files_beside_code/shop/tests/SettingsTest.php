<?php

use PHPUnit\Framework\TestCase;
use Shop\Settings;

class SettingsTest extends TestCase
{
    public function testRead(): void
    {
        self::assertSame(file(__DIR__ . '/fixtures/want.txt'), (new Settings())->read('mail'));
    }
}
