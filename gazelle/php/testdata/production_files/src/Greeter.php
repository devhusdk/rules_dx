<?php

namespace Acme;

final class Greeter
{
    public function greet(string $name): string
    {
        return \shout("hello $name");
    }
}
