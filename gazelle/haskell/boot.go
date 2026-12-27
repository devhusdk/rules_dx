package haskell

import (
	_ "embed"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
)

//go:embed boot_modules.txt
var bootModulesText string

var bootModules = parseBootModules(bootModulesText)

func parseBootModules(text string) map[string]string {
	packages := make(map[string]string)
	for line := range strings.Lines(text) {
		if module, pkg, ok := strings.Cut(strings.TrimSpace(line), " "); ok {
			packages[module] = pkg
		}
	}
	return packages
}

func IsStdLib(module string) bool { return bootModules[module] == basePackage }

func bootLibrary(module string) (label.Label, bool) {
	pkg, ok := bootModules[module]
	return label.New(bootHub, bootPackage, pkg), ok
}
