package php

import (
	_ "embed"
	"slices"
	"strings"
)

const phpunitNamespace = `PHPUnit\`

const phpunitPackage = "phpunit/phpunit"

var composerClasses = []string{`Composer\Autoload\ClassLoader`, `Composer\InstalledVersions`}

//go:embed builtins.txt
var builtinsText string

var builtinSet = func() map[string]struct{} {
	set := make(map[string]struct{})
	for line := range strings.SplitSeq(builtinsText, "\n") {
		if line = strings.TrimSpace(line); line != "" {
			set[line] = struct{}{}
		}
	}
	return set
}()

func IsStdLib(name string) bool {
	if name == "" || strings.Contains(name, `\`) {
		return false
	}
	return isBuiltin(name)
}

func isBuiltin(name string) bool {
	_, ok := builtinSet[strings.ToLower(name)]
	return ok
}

func alwaysLoaded(name string) bool {
	return strings.HasPrefix(name, phpunitNamespace) || slices.Contains(composerClasses, name) || isBuiltin(name)
}
