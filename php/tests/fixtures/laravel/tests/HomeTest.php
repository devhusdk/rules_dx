<?php

declare(strict_types=1);

use Illuminate\Foundation\Testing\TestCase;
use Illuminate\Support\Facades\Storage;

final class HomeTest extends TestCase
{
    public function testThePageRendersLogsAndStores(): void
    {
        $this->get("/")->assertOk()->assertSee("Welcome");

        self::assertSame("home", Storage::disk("local")->get("seen.txt"));
    }
}
