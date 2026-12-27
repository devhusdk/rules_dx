<?php

declare(strict_types=1);

use phpDocumentor\Reflection\DocBlock;
use phpDocumentor\Reflection\DocBlock\Tag;
use phpDocumentor\Reflection\DocBlock\Tags\BaseTag;
use phpDocumentor\Reflection\DocBlock\Tags\Param;
use phpDocumentor\Reflection\DocBlock\Tags\Property as PropertyTag;
use phpDocumentor\Reflection\DocBlock\Tags\PropertyRead;
use phpDocumentor\Reflection\DocBlock\Tags\PropertyWrite;
use phpDocumentor\Reflection\DocBlock\Tags\TagWithType;
use phpDocumentor\Reflection\DocBlock\Tags\Var_;
use phpDocumentor\Reflection\File\LocalFile;
use phpDocumentor\Reflection\Fqsen;
use phpDocumentor\Reflection\Php\Argument;
use phpDocumentor\Reflection\Php\Class_;
use phpDocumentor\Reflection\Php\Constant;
use phpDocumentor\Reflection\Php\Enum_;
use phpDocumentor\Reflection\Php\EnumCase;
use phpDocumentor\Reflection\Php\File;
use phpDocumentor\Reflection\Php\Function_;
use phpDocumentor\Reflection\Php\Interface_;
use phpDocumentor\Reflection\Php\Method;
use phpDocumentor\Reflection\Php\Project;
use phpDocumentor\Reflection\Php\ProjectFactory;
use phpDocumentor\Reflection\Php\Property;
use phpDocumentor\Reflection\Php\Trait_;

error_reporting(E_ALL & ~E_DEPRECATED & ~E_USER_DEPRECATED);

const FORMAT = 1;
const USAGE = "usage: php_dump.php --phar FILE --tool-version V --own FILE --scratch DIR --out FILE";

function fail_with(string $message): never
{
    fwrite(STDERR, "php_dump: " . $message . "\n");
    exit(1);
}

/**
 * @param list<string> $argv
 * @return array{phar: string, version: string, own: string, scratch: string, out: string}
 */
function parse_args(array $argv): array
{
    $flags = ["--phar", "--tool-version", "--own", "--scratch", "--out"];
    $options = [];
    $args = array_slice($argv, 1);
    while ($args !== []) {
        $flag = array_shift($args);
        if (!in_array($flag, $flags, true)) {
            fail_with("unknown argument '$flag'\n" . USAGE);
        }
        $value = array_shift($args);
        if ($value === null || $value === "") {
            fail_with("$flag needs a value\n" . USAGE);
        }
        if (array_key_exists($flag, $options)) {
            fail_with("$flag given more than once");
        }
        $options[$flag] = $value;
    }
    $required = static fn(string $flag): string => $options[$flag] ??
        fail_with("$flag is required\n" . USAGE);
    return [
        "phar" => $required("--phar"),
        "version" => $required("--tool-version"),
        "own" => $required("--own"),
        "scratch" => $required("--scratch"),
        "out" => $required("--out"),
    ];
}

function absolute(string $path, string $root): string
{
    return str_starts_with($path, "/") ? $path : $root . "/" . $path;
}

/** @return array<string, array{file: string, generated: bool}> */
function read_sources(string $path, string $root): array
{
    $text = file_get_contents($path);
    if ($text === false) {
        fail_with("cannot read manifest $path");
    }
    $sources = [];
    foreach (explode("\n", $text) as $line) {
        if ($line === "") {
            continue;
        }
        $row = explode("\t", $line);
        if (count($row) !== 3) {
            fail_with("$path has a malformed line: $line");
        }
        $absolute = absolute($row[0], $root);
        if (!is_file($absolute)) {
            fail_with("source file $absolute does not exist");
        }
        $sources[$absolute] = [
            "file" => $row[1],
            "generated" => $row[2] === "1",
        ];
    }
    return $sources;
}

function remove_tree(string $directory): void
{
    if (!is_dir($directory)) {
        return;
    }
    $names = scandir($directory);
    if ($names === false) {
        fail_with("cannot list $directory");
    }
    foreach (array_diff($names, [".", ".."]) as $name) {
        $path = $directory . "/" . $name;
        if (is_dir($path) && !is_link($path)) {
            remove_tree($path);
        } else {
            unlink($path);
        }
    }
    rmdir($directory);
}

/**
 * @template T of object
 * @param array<mixed> $items
 * @param class-string<T> $class
 * @return list<T>
 */
function instances(array $items, string $class): array
{
    $out = [];
    foreach ($items as $item) {
        if (!($item instanceof $class)) {
            fail_with(
                "phpDocumentor returned " .
                    get_debug_type($item) .
                    " where $class is expected",
            );
        }
        $out[] = $item;
    }
    return $out;
}

function text(string|Stringable|null $value): string
{
    return trim((string) $value);
}

function qualified(Fqsen|null $name): string
{
    return ltrim((string) $name, "\\");
}

/** @return array{tag: string, name: string, type: string, text: string} */
function tag(Tag $tag): array
{
    $named =
        $tag instanceof Param ||
        $tag instanceof PropertyTag ||
        $tag instanceof PropertyRead ||
        $tag instanceof PropertyWrite ||
        $tag instanceof Var_;
    return [
        "tag" => $tag->getName(),
        "name" => $named ? text($tag->getVariableName()) : "",
        "type" => $tag instanceof TagWithType ? text($tag->getType()) : "",
        "text" => text(
            $tag instanceof BaseTag ? $tag->getDescription()?->render() : $tag,
        ),
    ];
}

/** @return list<array<string, mixed>> */
function arguments(Method|Function_ $function): array
{
    return array_map(
        static fn(Argument $argument): array => [
            "name" => $argument->getName(),
            "type" => text($argument->getType()),
            "default" => text($argument->getDefault(false)),
            "variadic" => $argument->isVariadic(),
            "by_ref" => $argument->isByReference(),
        ],
        instances($function->getArguments(), Argument::class),
    );
}

/**
 * @param array<mixed> $items
 * @return list<string>
 */
function names(array $items): array
{
    $out = array_map(qualified(...), instances($items, Fqsen::class));
    sort($out);
    return $out;
}

/**
 * @param array{file: string, generated: bool} $source
 * @param array<string, mixed> $fields
 * @return array<string, mixed>
 */
function entry(
    string $type,
    Class_|Constant|Enum_|EnumCase|Function_|Interface_|Method|Property|Trait_ $element,
    string $parent,
    array $source,
    array $fields,
): array {
    $doc = $element->getDocBlock();
    return array_replace(
        [
            "type" => $type,
            "fqsen" => qualified($element->getFqsen()),
            "name" => $element->getName(),
            "parent" => $parent,
            "file" => $source["file"],
            "generated" => $source["generated"],
            "line" => $element->getLocation()->getLineNumber(),
            "summary" => text($doc?->getSummary()),
            "description" => text($doc?->getDescription()->render()),
            "tags" => array_map(
                tag(...),
                instances($doc?->getTags() ?? [], Tag::class),
            ),
            "visibility" => "public",
            "abstract" => false,
            "final" => false,
            "static" => false,
            "readonly" => false,
            "superclass" => "",
            "interfaces" => [],
            "traits" => [],
            "params" => [],
            "return_type" => "",
            "value_type" => "",
            "value" => "",
        ],
        $fields,
    );
}

/**
 * @param array{file: string, generated: bool} $source
 * @return list<array<string, mixed>>
 */
function members(Class_|Enum_|Interface_|Trait_ $owner, array $source): array
{
    $parent = qualified($owner->getFqsen());
    $out = [];
    foreach (instances($owner->getConstants(), Constant::class) as $constant) {
        $out[] = entry("constant", $constant, $parent, $source, [
            "visibility" => (string) $constant->getVisibility(),
            "final" => $constant->isFinal(),
            "value" => text($constant->getValue(false)),
        ]);
    }
    $properties = $owner instanceof Enum_ ? [] : $owner->getProperties();
    foreach (instances($properties, Property::class) as $property) {
        $out[] = entry("property", $property, $parent, $source, [
            "visibility" => (string) $property->getVisibility(),
            "static" => $property->isStatic(),
            "readonly" => $property->isReadOnly(),
            "value_type" => text($property->getType()),
            "value" => text($property->getDefault(false)),
        ]);
    }
    foreach (instances($owner->getMethods(), Method::class) as $method) {
        $out[] = entry("method", $method, $parent, $source, [
            "visibility" => (string) $method->getVisibility(),
            "abstract" => $method->isAbstract(),
            "final" => $method->isFinal(),
            "static" => $method->isStatic(),
            "params" => arguments($method),
            "return_type" => text($method->getReturnType()),
        ]);
    }
    return $out;
}

/**
 * @param array{file: string, generated: bool} $source
 * @return list<array<string, mixed>>
 */
function classes(File $file, array $source): array
{
    $out = [];
    foreach (instances($file->getClasses(), Class_::class) as $class) {
        $out[] = entry("class", $class, "", $source, [
            "abstract" => $class->isAbstract(),
            "final" => $class->isFinal(),
            "readonly" => $class->isReadOnly(),
            "superclass" => qualified($class->getParent()),
            "interfaces" => names($class->getInterfaces()),
            "traits" => names($class->getUsedTraits()),
        ]);
        array_push($out, ...members($class, $source));
    }
    foreach (
        instances($file->getInterfaces(), Interface_::class)
        as $interface
    ) {
        $out[] = entry("interface", $interface, "", $source, [
            "interfaces" => names($interface->getParents()),
        ]);
        array_push($out, ...members($interface, $source));
    }
    foreach (instances($file->getTraits(), Trait_::class) as $trait) {
        $out[] = entry("trait", $trait, "", $source, [
            "traits" => names($trait->getUsedTraits()),
        ]);
        array_push($out, ...members($trait, $source));
    }
    return $out;
}

/**
 * @param array{file: string, generated: bool} $source
 * @return list<array<string, mixed>>
 */
function enums(File $file, array $source): array
{
    $out = [];
    foreach (instances($file->getEnums(), Enum_::class) as $enum) {
        $out[] = entry("enum", $enum, "", $source, [
            "value_type" => text($enum->getBackedType()),
            "interfaces" => names($enum->getInterfaces()),
            "traits" => names($enum->getUsedTraits()),
        ]);
        $parent = qualified($enum->getFqsen());
        foreach (instances($enum->getCases(), EnumCase::class) as $case) {
            $out[] = entry("case", $case, $parent, $source, [
                "value" => text($case->getValue(false)),
            ]);
        }
        array_push($out, ...members($enum, $source));
    }
    return $out;
}

/**
 * @param array{file: string, generated: bool} $source
 * @return list<array<string, mixed>>
 */
function globals(File $file, array $source): array
{
    $out = [];
    foreach (instances($file->getFunctions(), Function_::class) as $function) {
        $out[] = entry("function", $function, "", $source, [
            "params" => arguments($function),
            "return_type" => text($function->getReturnType()),
        ]);
    }
    foreach (instances($file->getConstants(), Constant::class) as $constant) {
        $out[] = entry("constant", $constant, "", $source, [
            "value" => text($constant->getValue(false)),
        ]);
    }
    return $out;
}

/**
 * @param array<string, array{file: string, generated: bool}> $sources
 * @return list<array<string, mixed>>
 */
function objects(array $sources): array
{
    $files = [];
    foreach (array_keys($sources) as $path) {
        $files[] = new LocalFile($path);
    }
    try {
        $project = ProjectFactory::createInstance()->create("dx", $files);
    } catch (Throwable $error) {
        fail_with("cannot read the sources: " . $error->getMessage());
    }
    [$project] = instances([$project], Project::class);
    $out = [];
    foreach (instances($project->getFiles(), File::class) as $file) {
        $path = $file->getPath();
        $source =
            $sources[$path] ??
            fail_with("phpDocumentor reports the unexpected file $path");
        array_push(
            $out,
            ...classes($file, $source),
            ...enums($file, $source),
            ...globals($file, $source),
        );
    }
    return $out;
}

$argv ??= [];
$options = parse_args($argv);
$root = getcwd();
if ($root === false) {
    fail_with("cannot read the working directory");
}
$sources = read_sources($options["own"], $root);
if ($sources === []) {
    fail_with("--own lists no source file");
}
$scratch = absolute($options["scratch"], $root);
remove_tree($scratch);
if (!mkdir($scratch, 0777, true)) {
    fail_with("cannot create $scratch");
}
register_shutdown_function(static function () use ($root, $scratch): void {
    chdir($root);
    remove_tree($scratch);
});
putenv("HOME=" . $scratch);
chdir($scratch);

require "phar://" . absolute($options["phar"], $root) . "/vendor/autoload.php";

$json = json_encode(
    [
        "format" => FORMAT,
        "php" => PHP_VERSION,
        "phpdocumentor" => $options["version"],
        "objects" => objects($sources),
    ],
    JSON_UNESCAPED_SLASHES |
        JSON_UNESCAPED_UNICODE |
        JSON_THROW_ON_ERROR |
        JSON_PRETTY_PRINT,
);
$out = absolute($options["out"], $root);
if (file_put_contents($out, $json . "\n") === false) {
    fail_with("cannot write $out");
}
