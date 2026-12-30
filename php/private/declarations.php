<?php

declare(strict_types=1);

const BODY_CALLS = [
    "cancelled",
    "class_alias",
    "define",
    "func_get_arg",
    "func_get_args",
    "func_num_args",
];

const BODY_DECLARATIONS = [T_CLASS, T_ENUM, T_FUNCTION, T_INTERFACE, T_TRAIT];

/** @param list<PhpToken> $tokens */
function nextSignificant(array $tokens, int $at): int
{
    $at++;
    while (isset($tokens[$at]) && $tokens[$at]->isIgnorable()) {
        $at++;
    }
    return $at;
}

function isName(?PhpToken $token): bool
{
    return $token !== null &&
        preg_match('/^[A-Za-z_\x80-\xff]/', $token->text) === 1;
}

/** @param list<PhpToken> $tokens */
function closingBrace(array $tokens, int $open): ?int
{
    $depth = 0;
    for ($at = $open; isset($tokens[$at]); $at++) {
        if ($tokens[$at]->is(["{", T_CURLY_OPEN, T_DOLLAR_OPEN_CURLY_BRACES])) {
            $depth++;
        } elseif ($tokens[$at]->is("}") && --$depth === 0) {
            return $at;
        }
    }
    return null;
}

/** @param list<PhpToken> $tokens */
function bodyBrace(array $tokens, int $keyword): ?int
{
    $at = nextSignificant($tokens, $keyword);
    if (isset($tokens[$at]) && $tokens[$at]->text === "&") {
        $at = nextSignificant($tokens, $at);
    }
    if (isName($tokens[$at] ?? null)) {
        $at = nextSignificant($tokens, $at);
    }
    if (!isset($tokens[$at]) || !$tokens[$at]->is("(")) {
        return null;
    }
    for ($depth = 0; isset($tokens[$at]); $at++) {
        if ($tokens[$at]->is("(")) {
            $depth++;
        } elseif ($tokens[$at]->is(")")) {
            $depth--;
        } elseif ($depth === 0 && $tokens[$at]->is([";", "{"])) {
            return $tokens[$at]->is("{") ? $at : null;
        }
    }
    return null;
}

/** @param list<PhpToken> $tokens */
function namesDeclaration(array $tokens, int $at): bool
{
    return isName($tokens[nextSignificant($tokens, $at)] ?? null);
}

/** @param list<PhpToken> $tokens */
function mattersToOthers(array $tokens, int $at): bool
{
    $token = $tokens[$at];
    if ($token->is([T_STRING, T_NAME_FULLY_QUALIFIED])) {
        $name = strtolower(ltrim($token->text, "\\"));
        return in_array($name, BODY_CALLS, true);
    }
    return $token->is(BODY_DECLARATIONS) && namesDeclaration($tokens, $at);
}

/** @param list<PhpToken> $tokens */
function declaresForOthers(
    array $tokens,
    int $keyword,
    int $open,
    int $close,
): bool {
    $name = $tokens[nextSignificant($tokens, $keyword)]->text;
    if (strtolower($name) === "casts") {
        return true;
    }
    for ($at = $open + 1; $at < $close; $at++) {
        if (mattersToOthers($tokens, $at)) {
            return true;
        }
    }
    return false;
}

/** @param list<PhpToken> $tokens */
function verbatim(array $tokens, int $from, int $to): string
{
    $slice = array_slice($tokens, $from, $to - $from);
    return implode("", array_column($slice, "text"));
}

/** @param list<PhpToken> $tokens */
function traitEnd(array $tokens, int $at): ?int
{
    if (!$tokens[$at]->is(T_TRAIT) || !namesDeclaration($tokens, $at)) {
        return null;
    }
    while (isset($tokens[$at]) && !$tokens[$at]->is("{")) {
        $at++;
    }
    return closingBrace($tokens, $at);
}

/**
 * @param list<PhpToken> $tokens
 * @return array{string, int}
 */
function functionAt(array $tokens, int $at): array
{
    $open = bodyBrace($tokens, $at);
    $close = $open === null ? null : closingBrace($tokens, $open);
    if ($close === null) {
        return [$tokens[$at]->text, $at + 1];
    }
    $text = declaresForOthers($tokens, $at, $open, $close)
        ? verbatim($tokens, $at, $close + 1)
        : verbatim($tokens, $at, $open) . "{}";
    return [$text, $close + 1];
}

/**
 * @param list<PhpToken> $tokens
 * @return array{string, int}
 */
function declarationAt(array $tokens, int $at): array
{
    if ($tokens[$at]->is(T_FUNCTION)) {
        return functionAt($tokens, $at);
    }
    $end = traitEnd($tokens, $at) ?? $at;
    return [verbatim($tokens, $at, $end + 1), $end + 1];
}

/** @param list<PhpToken> $tokens */
function hasMigration(array $tokens): bool
{
    foreach ($tokens as $at => $token) {
        $parent = $tokens[nextSignificant($tokens, $at)]->text ?? "";
        if ($token->is(T_EXTENDS) && str_ends_with($parent, "Migration")) {
            return true;
        }
    }
    return false;
}

function declarationsOf(string $code): string
{
    $tokens = array_values(PhpToken::tokenize($code));
    if (hasMigration($tokens)) {
        return $code;
    }
    $out = "";
    for ($at = 0; isset($tokens[$at]); ) {
        [$text, $at] = declarationAt($tokens, $at);
        $out .= $text;
    }
    return $out;
}

/** @param list<string> $args */
function writeDeclarations(array $args): void
{
    if (count($args) % 2 !== 0) {
        fwrite(STDERR, "usage: declarations.php (<src> <out>)...\n");
        exit(1);
    }
    foreach (array_chunk($args, 2) as [$src, $out]) {
        $code = file_get_contents($src);
        if ($code === false) {
            fwrite(STDERR, "cannot read " . $src . "\n");
            exit(1);
        }
        $text = str_ends_with($src, ".php") ? declarationsOf($code) : $code;
        if (file_put_contents($out, $text) !== strlen($text)) {
            fwrite(STDERR, "cannot write " . $out . "\n");
            exit(1);
        }
    }
}

if (get_included_files()[0] === __FILE__) {
    $argv ??= [];
    $args = array_slice($argv, 1);
    if (str_starts_with($args[0] ?? "", "@")) {
        $args = file(substr($args[0], 1), FILE_IGNORE_NEW_LINES);
        if ($args === false) {
            fwrite(STDERR, "cannot read the parameter file\n");
            exit(1);
        }
        $args = array_map(
            static fn(string $line): string => rtrim($line, "\r"),
            $args,
        );
    }
    writeDeclarations($args);
}
