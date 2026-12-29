<?php

declare(strict_types=1);

use Illuminate\Contracts\Console\Kernel;
use Illuminate\Foundation\Application;
use Illuminate\Foundation\Testing\TestCase;
use Illuminate\Support\Facades\Storage;

final class HomeTest extends TestCase
{
    public function createApplication(): Application
    {
        $app = require __DIR__ . "/../bootstrap/app.php";
        assert($app instanceof Application);
        $app->make(Kernel::class)->bootstrap();

        return $app;
    }

    public function testThePageRendersLogsAndStores(): void
    {
        $this->get("/")->assertOk()->assertSee("Welcome");

        self::assertSame("home", Storage::disk("local")->get("seen.txt"));
    }
}
