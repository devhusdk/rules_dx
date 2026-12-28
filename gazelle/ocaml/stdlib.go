package ocaml

import (
	_ "embed"
	"slices"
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

func wellKnown(c *config.Config, refs []common.ImportRef) map[string]string {
	labels := make(map[string]string, len(toolchainLibraries))
	for module, name := range toolchainLibraries {
		labels[module] = common.RulesDxLabel(c, "ocaml", name).String()
	}
	for _, ref := range refs {
		if ref.Optional || !slices.Contains(syntaxTreeModules, ref.Root) {
			continue
		}
		if packages, _ := common.ExternalLabels(c, ecosystem, ref.Root); len(packages) == 0 {
			labels[ref.Root] = common.RulesDxLabel(c, "ocaml", "compiler_libs").String()
		}
	}
	return labels
}

var syntaxTreeModules = []string{
	"Ast_helper", "Ast_iterator", "Ast_mapper", "Asttypes", "Docstrings", "Location", "Longident",
	"Parse", "Parsetree", "Pprintast", "Printast", "Syntaxerr",
}

var toolchainLibraries = map[string]string{
	"Event":      "threads",
	"Str":        "str",
	"Thread":     "threads",
	"Unix":       "unix",
	"UnixLabels": "unix",
}
