<?php

declare(strict_types=1);

use App\Kernel;
use Symfony\Bundle\FrameworkBundle\Test\WebTestCase;

final class HomeTest extends WebTestCase
{
    protected static function getKernelClass(): string
    {
        return Kernel::class;
    }

    public function testRendersTheHomePage(): void
    {
        $client = static::createClient();
        $client->request("GET", "/");

        self::assertResponseIsSuccessful();
        self::assertSelectorTextContains("h1", "Symfony");
    }
}
