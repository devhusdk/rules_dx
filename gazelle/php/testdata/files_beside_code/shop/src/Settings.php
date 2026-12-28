<?php

namespace Shop;

class Settings
{
    public function read(string $name): array
    {
        return [
            file_get_contents(__DIR__ . '/settings.txt'),
            file_get_contents(dirname(__DIR__) . "/config/shop.yml"),
            file_get_contents(__DIR__ . '/../words/list.txt'),
            file_get_contents(__DIR__ . '/../templates/' . $name . '.txt'),
            file_get_contents(__DIR__ . '/missing.txt'),
        ];
    }
}
