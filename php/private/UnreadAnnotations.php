<?php

declare(strict_types=1);

namespace Dx\PhpUnit;

use PHPUnit\Event\Event;
use PHPUnit\Event\Facade;
use PHPUnit\Event\TestSuite\Loaded;
use PHPUnit\Event\Tracer\Tracer;
use PHPUnit\Framework\TestCase;
use PHPUnit\Metadata\Api\HookMethods;
use PHPUnit\Metadata\Parser\Registry;
use PHPUnit\TextUI\Configuration\Registry as Configuration;
use PHPUnit\Util\Test;
use ReflectionClass;
use ReflectionMethod;

final class UnreadAnnotations implements Tracer
{
    private const array HOOKS = [
        "beforeClass",
        "before",
        "preCondition",
        "postCondition",
        "after",
        "afterClass",
    ];

    private const array DATA = ["dataProvider", "testWith"];

    public static function register(): void
    {
        Facade::instance()->registerTracer(new self());
    }

    public function trace(Event $event): void
    {
        if ($event instanceof Loaded) {
            self::check();
        }
    }

    private static function check(): void
    {
        $testFiles = array_map(
            realpath(...),
            Configuration::get()->cliArguments(),
        );
        $problems = [];
        foreach (get_declared_classes() as $name) {
            $class = new ReflectionClass($name);
            if (
                $class->isAbstract() ||
                !$class->isSubclassOf(TestCase::class) ||
                !in_array($class->getFileName(), $testFiles, true)
            ) {
                continue;
            }
            foreach ($class->getMethods() as $method) {
                $problem = self::isInPackage($method)
                    ? null
                    : self::problem($method);
                if ($problem !== null) {
                    $problems[$method->class . "::" . $method->name] = $problem;
                }
            }
        }
        foreach ($problems as $method => [$effect, $annotation]) {
            Facade::emitter()->testRunnerTriggeredPhpunitWarning(
                sprintf(
                    "%s() %s: PHPUnit does not read the annotation @%s. Add the attribute #[\\PHPUnit\\Framework\\Attributes\\%s]",
                    $method,
                    $effect,
                    $annotation,
                    ucfirst($annotation),
                ),
            );
        }
    }

    private static function isInPackage(ReflectionMethod $method): bool
    {
        $file = strtr((string) $method->getFileName(), "\\", "/");

        return str_contains($file, "/vendor/");
    }

    /** @return array{string, string}|null */
    private static function problem(ReflectionMethod $method): ?array
    {
        $annotations = self::annotations($method);
        if ($annotations === []) {
            return null;
        }
        $isTest = Test::isTestMethod($method);
        if (
            $method->isPublic() &&
            !$isTest &&
            in_array("test", $annotations, true)
        ) {
            return ["never runs", "test"];
        }
        $hook = array_first(array_intersect($annotations, self::HOOKS));
        if (
            $hook !== null &&
            !new HookMethods(Facade::emitter())->isHookMethod($method)
        ) {
            return ["never runs", $hook];
        }
        $data = array_first(array_intersect($annotations, self::DATA));
        if (
            $data !== null &&
            $isTest &&
            $method->getNumberOfRequiredParameters() === 0 &&
            !self::hasData($method)
        ) {
            return ["runs without its data sets", $data];
        }

        return null;
    }

    private static function hasData(ReflectionMethod $method): bool
    {
        $metadata = Registry::parser()->forMethod(
            $method->class,
            $method->name,
        );

        return $metadata->isDataProvider()->isNotEmpty() ||
            $metadata->isDataProviderClosure()->isNotEmpty() ||
            $metadata->isTestWith()->isNotEmpty();
    }

    /** @return list<string> */
    private static function annotations(ReflectionMethod $method): array
    {
        preg_match_all(
            "~^[\s/*]*@([A-Za-z]+)(?=[\s*]|$)~m",
            (string) $method->getDocComment(),
            $matches,
        );

        return $matches[1];
    }
}
