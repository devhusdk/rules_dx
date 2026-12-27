package ocaml

import (
	_ "embed"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
)

//go:embed stdlib_modules.txt
var stdlibModulesText string

var stdlibModules = parseStdlibModules(stdlibModulesText)

func parseStdlibModules(text string) map[string][]string {
	out := make(map[string][]string)
	for line := range strings.SplitSeq(text, "\n") {
		if fields := strings.Fields(line); len(fields) > 0 {
			out[fields[0]] = fields[1:]
		}
	}
	return out
}

func IsStdLib(module string) bool {
	_, ok := stdlibModules[module]
	return ok
}

func inCompiler(module string) bool {
	_, library := toolchainLibraries[module]
	return library || IsStdLib(module)
}

func wellKnown(c *config.Config) map[string]string {
	labels := make(map[string]string, len(toolchainLibraries))
	for module, name := range toolchainLibraries {
		labels[module] = common.RulesDxLabel(c, "ocaml", name).String()
	}
	return labels
}

var toolchainLibraries = map[string]string{
	"Event":      "threads",
	"Str":        "str",
	"Thread":     "threads",
	"Unix":       "unix",
	"UnixLabels": "unix",
}
