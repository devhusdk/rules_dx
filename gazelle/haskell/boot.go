package haskell

import (
	_ "embed"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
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

func bootLibrary(c *config.Config, module string) (label.Label, bool) {
	pkg, ok := bootModules[module]
	return common.RulesDxLabel(c, bootPackage, pkg), ok
}

func isBootLibrary(c *config.Config, dep label.Label) bool {
	return dep == common.RulesDxLabel(c, bootPackage, dep.Name)
}
