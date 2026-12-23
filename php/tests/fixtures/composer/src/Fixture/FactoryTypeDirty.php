<?php

declare(strict_types=1);

namespace Fixture;

use Psr\Http\Message\RequestFactoryInterface;
use Psr\Http\Message\RequestInterface;

final class FactoryTypeDirty
{
    public static function request(RequestFactoryInterface $factory): RequestInterface
    {
        return $factory->createRequest(1, '/');
    }
}
